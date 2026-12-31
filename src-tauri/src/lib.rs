mod obs;
mod replay;
mod settings;
mod timeline;

use std::{fs, path::PathBuf, process::Command, sync::Mutex, thread, time::Duration};

use obs::{ObsClient, ObsConnectionStatus, ObsError};
use replay::ReplayEntry;
use serde::Serialize;
use serde_json::json;
use settings::AppSettings;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{
    Builder as GlobalShortcutBuilder, GlobalShortcutExt, ShortcutState,
};
use timeline::TimelineSnapshot;

struct RuntimeState {
    obs_status: ObsConnectionStatus,
    recording_active: Option<bool>,
    replay_buffer_active: Option<bool>,
    settings: AppSettings,
    latest_replay: Option<ReplayEntry>,
}

impl Default for RuntimeState {
    fn default() -> Self {
        Self {
            obs_status: ObsConnectionStatus::Disconnected,
            recording_active: None,
            replay_buffer_active: None,
            settings: AppSettings::default(),
            latest_replay: None,
        }
    }
}

struct AppContext {
    obs_client: Mutex<Option<ObsClient>>,
    state: Mutex<RuntimeState>,
}

impl Default for AppContext {
    fn default() -> Self {
        Self {
            obs_client: Mutex::new(None),
            state: Mutex::new(RuntimeState::default()),
        }
    }
}

#[derive(Debug, Serialize)]
struct AppStatus {
    obs_status: ObsConnectionStatus,
    recording_active: Option<bool>,
    replay_buffer_active: Option<bool>,
    latest_replay: Option<ReplayEntry>,
    replay_seconds: u32,
    retention_locked: bool,
}

#[derive(Debug, Serialize)]
struct CommandResult {
    ok: bool,
    message: String,
}

#[derive(Debug, Serialize)]
struct SaveSettingsResult {
    ok: bool,
    message: String,
    settings: AppSettings,
}

#[derive(Debug, Serialize)]
struct CaptureReplayResult {
    ok: bool,
    message: String,
    replay: ReplayEntry,
}

#[derive(Debug, Serialize)]
struct KeepReplayResult {
    ok: bool,
    message: String,
    replay: ReplayEntry,
}

#[derive(Debug, Serialize)]
struct CleanupResult {
    ok: bool,
    message: String,
    deleted_count: usize,
    timeline: TimelineSnapshot,
}

#[tauri::command]
fn get_app_status(ctx: State<'_, AppContext>) -> Result<AppStatus, String> {
    let _ = refresh_obs_output_status(ctx.inner());
    let state = ctx.state.lock().map_err(|error| error.to_string())?;
    Ok(AppStatus {
        obs_status: state.obs_status,
        recording_active: state.recording_active,
        replay_buffer_active: state.replay_buffer_active,
        latest_replay: state.latest_replay.clone(),
        replay_seconds: state.settings.replay_seconds,
        retention_locked: state.settings.retention_locked,
    })
}

#[tauri::command]
fn load_settings(ctx: State<'_, AppContext>) -> Result<AppSettings, String> {
    Ok(ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    mut settings: AppSettings,
    ctx: State<'_, AppContext>,
) -> Result<SaveSettingsResult, String> {
    settings.validate()?;
    settings.normalize_dirs()?;
    settings.validate()?;

    settings.shortcut_capture_recent = settings.shortcut_capture_recent.trim().to_owned();
    settings.shortcut_open_latest = settings.shortcut_open_latest.trim().to_owned();
    if !settings.shortcut_capture_recent.is_empty()
        && settings
            .shortcut_capture_recent
            .eq_ignore_ascii_case(&settings.shortcut_open_latest)
    {
        return Err("两个快捷键不能相同。".into());
    }

    let (reconnect_needed, shortcuts_changed) = {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        let obs_changed = state.settings.obs_host != settings.obs_host
            || state.settings.obs_port != settings.obs_port
            || state.settings.obs_password != settings.obs_password;
        let sc_changed = state.settings.shortcut_capture_recent != settings.shortcut_capture_recent
            || state.settings.shortcut_open_latest != settings.shortcut_open_latest;
        settings::save(&app, &settings)?;
        state.settings = settings.clone();
        state.latest_replay = replay::latest_replay(&settings).unwrap_or(None);
        if obs_changed {
            state.obs_status = ObsConnectionStatus::Disconnected;
            state.recording_active = None;
            state.replay_buffer_active = None;
        }
        (obs_changed, sc_changed)
    };

    if reconnect_needed {
        if let Ok(mut client) = ctx.obs_client.lock() {
            *client = None;
        }
    }
    if shortcuts_changed {
        apply_shortcuts(&app, &settings)?;
    }
    ensure_data_dirs(&settings);
    apply_window_theme(&app, &settings.theme);

    Ok(SaveSettingsResult {
        ok: true,
        message: "设置已保存。".into(),
        settings,
    })
}

#[tauri::command]
fn set_retention_locked(
    app: AppHandle,
    locked: bool,
    ctx: State<'_, AppContext>,
) -> Result<SaveSettingsResult, String> {
    let settings = {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        let mut updated = state.settings.clone();
        updated.retention_locked = locked;
        settings::save(&app, &updated)?;
        state.settings = updated.clone();
        updated
    };
    let message = if locked {
        "已开启锁定保留，暂停自动清理。"
    } else {
        "已关闭锁定保留，恢复自动清理。"
    };
    Ok(SaveSettingsResult {
        ok: true,
        message: message.into(),
        settings,
    })
}

#[tauri::command]
fn connect_obs(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let version = with_obs(ctx.inner(), true, |obs| obs.request("GetVersion", json!({})))?;
    let _ = refresh_obs_output_status(ctx.inner());
    let obs_version = version["obsVersion"].as_str().unwrap_or("未知版本");
    Ok(success(&format!("已连接 OBS {obs_version}。")))
}

#[tauri::command]
fn get_obs_record_directory(ctx: State<'_, AppContext>) -> Result<String, String> {
    with_obs(ctx.inner(), true, |obs| obs.get_record_directory())
}

#[tauri::command]
fn detect_obs_path(ctx: State<'_, AppContext>) -> Result<String, String> {
    let configured = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .obs_exe_path
        .clone();
    find_obs_executable(&configured)
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| "未自动找到 obs64.exe，请手动选择 OBS 程序路径。".into())
}

#[tauri::command]
fn launch_obs(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();

    // First check if OBS WebSocket is already reachable (covers custom executable names).
    if with_obs(ctx.inner(), true, |obs| obs.request("GetVersion", json!({}))).is_ok() {
        let _ = refresh_obs_output_status(ctx.inner());
        return Ok(success("OBS 已在运行并连接。"));
    }

    if is_obs_process_running() {
        let version = with_obs(ctx.inner(), true, |obs| obs.request("GetVersion", json!({})))?;
        let _ = refresh_obs_output_status(ctx.inner());
        let obs_version = version["obsVersion"].as_str().unwrap_or("未知版本");
        return Ok(success(&format!("OBS 已在运行，已连接 {obs_version}。")));
    }

    let exe = find_obs_executable(&settings.obs_exe_path)
        .ok_or_else(|| "未找到 obs64.exe，请在「设置与 OBS」中选择 OBS 程序路径。".to_string())?;
    let work_dir = exe
        .parent()
        .ok_or_else(|| "无法确定 OBS 所在目录。".to_string())?;

    let mut command = Command::new(&exe);
    command.current_dir(work_dir);
    if settings.minimize_obs_to_tray {
        command.arg("--minimize-to-tray");
    }
    if settings.auto_start_replay_buffer {
        command.arg("--startreplaybuffer");
    }
    if settings.auto_start_recording {
        command.arg("--startrecording");
    }
    command
        .spawn()
        .map_err(|error| format!("启动 OBS 失败：{error}"))?;

    for _ in 0..12 {
        thread::sleep(Duration::from_secs(1));
        if with_obs(ctx.inner(), true, |obs| obs.request("GetVersion", json!({}))).is_ok() {
            let _ = refresh_obs_output_status(ctx.inner());
            return Ok(success("OBS 已启动并连接。"));
        }
    }

    Ok(success("OBS 已在后台启动，请稍候片刻后点击“连接 OBS”。"))
}

fn find_obs_executable(configured: &str) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        let candidate = PathBuf::from(trimmed);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    #[cfg(target_os = "windows")]
    {
        const CANDIDATES: [&str; 6] = [
            r"C:\Program Files\obs-studio\bin\64bit\obs64.exe",
            r"D:\Program Files\obs-studio\bin\64bit\obs64.exe",
            r"C:\Program Files (x86)\obs-studio\bin\64bit\obs64.exe",
            r"D:\Program Files (x86)\obs-studio\bin\64bit\obs64.exe",
            r"D:\app\obs-studio\bin\64bit\obs64.exe",
            r"D:\OBS\obs-studio\bin\64bit\obs64.exe",
        ];
        for path in CANDIDATES {
            let candidate = PathBuf::from(path);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        use std::os::windows::process::CommandExt;
        if let Ok(output) = Command::new("where")
            .arg("obs64.exe")
            .creation_flags(0x0800_0000)
            .output()
        {
            if output.status.success() {
                if let Some(first) = String::from_utf8_lossy(&output.stdout).lines().next() {
                    let candidate = PathBuf::from(first.trim());
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    None
}

fn is_obs_process_running() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(output) = Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq obs64.exe", "/NH"])
            .creation_flags(0x0800_0000)
            .output()
        {
            return String::from_utf8_lossy(&output.stdout)
                .to_ascii_lowercase()
                .contains("obs64.exe");
        }
    }
    false
}

#[tauri::command]
fn toggle_replay_buffer(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let is_running = with_obs(ctx.inner(), true, |obs| {
        obs.request("GetReplayBufferStatus", json!({}))
    })?["outputActive"]
        .as_bool()
        .unwrap_or(false);

    if is_running {
        match with_obs(ctx.inner(), true, |obs| {
            obs.request("StopReplayBuffer", json!({}))
        }) {
            Ok(_) => {}
            Err(error) if is_not_active_error(&error) => {}
            Err(error) => return Err(error),
        }
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        state.replay_buffer_active = Some(false);
        Ok(success("已停止回放缓存。"))
    } else {
        let result = with_obs(ctx.inner(), false, |obs| {
            obs.request("StartReplayBuffer", json!({}))
        });
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        match result {
            Ok(_) => {
                state.replay_buffer_active = Some(true);
                Ok(success("已启动回放缓存。"))
            }
            Err(error) if is_already_active_error(&error) => {
                state.replay_buffer_active = Some(true);
                Ok(success("回放缓存已在 OBS 中运行，已同步状态。"))
            }
            Err(error) => {
                state.replay_buffer_active = Some(false);
                Err(error)
            }
        }
    }
}

#[tauri::command]
fn toggle_timeline_recording(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let is_running = with_obs(ctx.inner(), true, |obs| {
        obs.request("GetRecordStatus", json!({}))
    })?["outputActive"]
        .as_bool()
        .unwrap_or(false);

    if is_running {
        match with_obs(ctx.inner(), true, |obs| obs.request("StopRecord", json!({}))) {
            Ok(_) => {}
            Err(error) if is_not_active_error(&error) => {}
            Err(error) => return Err(error),
        }
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        state.recording_active = Some(false);
        Ok(success("已停止分片录制。"))
    } else {
        let result = with_obs(ctx.inner(), false, |obs| {
            obs.request("StartRecord", json!({}))
        });
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        match result {
            Ok(_) => {
                state.recording_active = Some(true);
                Ok(success("已启动分片录制。"))
            }
            Err(error) if is_already_active_error(&error) => {
                state.recording_active = Some(true);
                Ok(success("分片录制已在 OBS 中运行，已同步状态。"))
            }
            Err(error) => {
                state.recording_active = Some(false);
                Err(error)
            }
        }
    }
}

fn is_already_active_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("already active") || lower.contains("already running")
}

fn is_not_active_error(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("not active") || lower.contains("not running")
}

#[tauri::command]
fn split_record_file(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    with_obs(ctx.inner(), false, |obs| obs.split_record_file())?;
    Ok(success("已通知 OBS 分割当前分片。"))
}

#[tauri::command]
fn capture_recent_replay(ctx: State<'_, AppContext>) -> Result<CaptureReplayResult, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();

    let event = with_obs(ctx.inner(), false, |obs| {
        obs.request_until_event("SaveReplayBuffer", json!({}), "ReplayBufferSaved")
    })?;
    let replay_path = event["savedReplayPath"]
        .as_str()
        .ok_or("OBS 未返回已保存的回放路径。")?;

    let entry = replay::save_temp_replay(&settings, &PathBuf::from(replay_path), settings.replay_seconds)?;
    {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        state.latest_replay = Some(entry.clone());
    }

    Ok(CaptureReplayResult {
        ok: true,
        message: "已获取最新内存回放。".into(),
        replay: entry,
    })
}

#[tauri::command]
fn list_replays(ctx: State<'_, AppContext>) -> Result<Vec<ReplayEntry>, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    replay::list_replays(&settings)
}

#[tauri::command]
fn keep_replay(path: String, ctx: State<'_, AppContext>) -> Result<KeepReplayResult, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    let entry = replay::keep_replay(&settings, &path)?;
    {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        if state
            .latest_replay
            .as_ref()
            .is_some_and(|item| item.path == path)
        {
            state.latest_replay = Some(entry.clone());
        }
    }
    Ok(KeepReplayResult {
        ok: true,
        message: "已保留该回放片段。".into(),
        replay: entry,
    })
}

#[tauri::command]
fn delete_replay(path: String, ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    replay::delete_replay(&settings, &path)?;
    {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        if state
            .latest_replay
            .as_ref()
            .is_some_and(|item| item.path == path)
        {
            state.latest_replay = replay::latest_replay(&settings).unwrap_or(None);
        }
    }
    Ok(success("回放已删除。"))
}

#[tauri::command]
fn delete_all_replays(scope: String, ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    let deleted = replay::delete_all_replays(&settings, &scope)?;
    {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        state.latest_replay = replay::latest_replay(&settings).unwrap_or(None);
    }
    if deleted == 0 {
        Ok(success("没有可删除的回放。"))
    } else {
        Ok(success(&format!("已删除 {deleted} 个回放。")))
    }
}

#[tauri::command]
fn open_replay_dir(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let path = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .replay_path()?;
    open_directory(&path, "回放保存目录")
}

#[tauri::command]
fn get_timeline(ctx: State<'_, AppContext>) -> Result<TimelineSnapshot, String> {
    let (settings, recording_active) = {
        let state = ctx.state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.recording_active.unwrap_or(false))
    };
    let (snapshot, _) = timeline::refresh_with_retention(&settings, recording_active)?;
    Ok(snapshot)
}

#[tauri::command]
fn run_retention_cleanup(ctx: State<'_, AppContext>) -> Result<CleanupResult, String> {
    let (settings, recording_active) = {
        let state = ctx.state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.recording_active.unwrap_or(false))
    };
    if settings.retention_locked {
        let snapshot = timeline::build_snapshot(&settings, recording_active)?;
        return Ok(CleanupResult {
            ok: true,
            message: "已锁定保留，未删除任何分片。".into(),
            deleted_count: 0,
            timeline: snapshot,
        });
    }
    let deleted_count = timeline::enforce_retention(&settings, recording_active)?;
    let snapshot = timeline::build_snapshot(&settings, recording_active)?;
    let message = if deleted_count > 0 {
        format!("已清理 {deleted_count} 个旧分片。")
    } else {
        "当前无需清理。".into()
    };
    Ok(CleanupResult {
        ok: true,
        message,
        deleted_count,
        timeline: snapshot,
    })
}

#[tauri::command]
fn set_shortcuts_suspended(
    app: AppHandle,
    suspended: bool,
    ctx: State<'_, AppContext>,
) -> Result<(), String> {
    if suspended {
        let _ = app.global_shortcut().unregister_all();
        Ok(())
    } else {
        let settings = ctx
            .state
            .lock()
            .map_err(|error| error.to_string())?
            .settings
            .clone();
        apply_shortcuts(&app, &settings)
    }
}

#[tauri::command]
fn keep_segment(path: String, ctx: State<'_, AppContext>) -> Result<KeepReplayResult, String> {
    let (settings, recording_active) = {
        let state = ctx.state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.recording_active.unwrap_or(false))
    };
    timeline::verify_segment_sealed(&settings, &path, recording_active)?;
    let entry = replay::keep_segment_copy(&settings, &path)?;
    {
        let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
        state.latest_replay = replay::latest_replay(&settings).unwrap_or(Some(entry.clone()));
    }
    Ok(KeepReplayResult {
        ok: true,
        message: "已保留该分片到「已保留回放」。".into(),
        replay: entry,
    })
}

#[tauri::command]
fn delete_segment(path: String, ctx: State<'_, AppContext>) -> Result<CleanupResult, String> {
    let (settings, recording_active) = {
        let state = ctx.state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.recording_active.unwrap_or(false))
    };
    timeline::delete_segment(&settings, &path, recording_active)?;
    let snapshot = timeline::build_snapshot(&settings, recording_active)?;
    Ok(CleanupResult {
        ok: true,
        message: "已删除该分片。".into(),
        deleted_count: 1,
        timeline: snapshot,
    })
}

#[tauri::command]
fn delete_all_segments(ctx: State<'_, AppContext>) -> Result<CleanupResult, String> {
    let (settings, recording_active) = {
        let state = ctx.state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.recording_active.unwrap_or(false))
    };
    let (deleted_count, skipped_active) = timeline::delete_all_segments(&settings, recording_active)?;
    let snapshot = timeline::build_snapshot(&settings, recording_active)?;
    let message = if skipped_active > 0 {
        format!("已删除 {deleted_count} 个分片（跳过 {skipped_active} 个正在写入的分片）。")
    } else if deleted_count > 0 {
        format!("已删除全部 {deleted_count} 个分片。")
    } else {
        "没有可删除的分片。".into()
    };
    Ok(CleanupResult {
        ok: true,
        message,
        deleted_count,
        timeline: snapshot,
    })
}

#[tauri::command]
fn open_segments_dir(ctx: State<'_, AppContext>) -> Result<CommandResult, String> {
    let path = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .segments_path()?;
    open_directory(&path, "分片录像目录")
}

fn open_directory(path: &PathBuf, label: &str) -> Result<CommandResult, String> {
    fs::create_dir_all(path).map_err(|error| format!("无法创建{label}：{error}"))?;
    let canonical = fs::canonicalize(path).map_err(|error| format!("无法访问{label}：{error}"))?;

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&canonical)
            .spawn()
            .map_err(|error| format!("无法打开{label}：{error}"))?;
        Ok(success(&format!("已打开{label}。")))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = canonical;
        Err(format!("当前平台不支持打开{label}。"))
    }
}

fn refresh_obs_output_status(ctx: &AppContext) -> Result<(), String> {
    let Ok(mut slot) = ctx.obs_client.try_lock() else {
        return Ok(());
    };
    let Some(client) = slot.as_mut() else {
        return Ok(());
    };

    let recording_active = match client.request("GetRecordStatus", json!({})) {
        Ok(response) => response["outputActive"].as_bool(),
        Err(error) => {
            if error.is_transport() {
                *slot = None;
                mark_obs_error(ctx)?;
                return Ok(());
            }
            None
        }
    };
    let replay_buffer_active = match client.request("GetReplayBufferStatus", json!({})) {
        Ok(response) => response["outputActive"].as_bool(),
        Err(error) => {
            if error.is_transport() {
                *slot = None;
                mark_obs_error(ctx)?;
                return Ok(());
            }
            None
        }
    };

    let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
    state.obs_status = ObsConnectionStatus::Connected;
    state.recording_active = recording_active;
    state.replay_buffer_active = replay_buffer_active;
    Ok(())
}

fn mark_obs_error(ctx: &AppContext) -> Result<(), String> {
    let mut state = ctx.state.lock().map_err(|error| error.to_string())?;
    state.obs_status = ObsConnectionStatus::Error;
    state.recording_active = None;
    state.replay_buffer_active = None;
    Ok(())
}

fn with_obs<T, F>(
    ctx: &AppContext,
    retry_request_after_reconnect: bool,
    mut operation: F,
) -> Result<T, String>
where
    F: FnMut(&mut ObsClient) -> Result<T, ObsError>,
{
    let settings = ctx
        .state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();

    let mut slot = ctx.obs_client.lock().map_err(|error| error.to_string())?;
    if slot.is_none() {
        match ObsClient::connect(&settings) {
            Ok(client) => {
                *slot = Some(client);
                if let Ok(mut state) = ctx.state.lock() {
                    state.obs_status = ObsConnectionStatus::Connected;
                }
            }
            Err(error) => {
                let _ = mark_obs_error(ctx);
                return Err(error.to_string());
            }
        }
    }

    let first_result = {
        let client = slot.as_mut().expect("client just connected");
        operation(client)
    };

    match first_result {
        Ok(value) => {
            if let Ok(mut state) = ctx.state.lock() {
                state.obs_status = ObsConnectionStatus::Connected;
            }
            Ok(value)
        }
        Err(error) if error.is_transport() => {
            let mut replacement = match ObsClient::connect(&settings) {
                Ok(client) => client,
                Err(reconnect_error) => {
                    *slot = None;
                    let _ = mark_obs_error(ctx);
                    return Err(format!("OBS 连接中断，重连失败：{reconnect_error}"));
                }
            };
            if !retry_request_after_reconnect {
                *slot = Some(replacement);
                if let Ok(mut state) = ctx.state.lock() {
                    state.obs_status = ObsConnectionStatus::Connected;
                }
                return Err("OBS 连接在操作中断开，已重新连接，请确认状态后重试。".into());
            }
            match operation(&mut replacement) {
                Ok(value) => {
                    *slot = Some(replacement);
                    if let Ok(mut state) = ctx.state.lock() {
                        state.obs_status = ObsConnectionStatus::Connected;
                    }
                    Ok(value)
                }
                Err(second_error) => {
                    if second_error.is_transport() {
                        *slot = None;
                        let _ = mark_obs_error(ctx);
                    } else {
                        *slot = Some(replacement);
                    }
                    Err(second_error.to_string())
                }
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

fn success(message: &str) -> CommandResult {
    CommandResult {
        ok: true,
        message: message.into(),
    }
}

fn ensure_data_dirs(settings: &AppSettings) {
    if let Ok(replay_root) = settings.replay_path() {
        let _ = fs::create_dir_all(replay_root.join("temp"));
        let _ = fs::create_dir_all(replay_root.join("saved"));
    }
    if let Ok(segments_root) = settings.segments_path() {
        let _ = fs::create_dir_all(segments_root);
    }
}

fn apply_window_theme(app: &AppHandle, theme: &str) {
    let target = if matches!(theme, "dark" | "lavender" | "forest") {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    };
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(Some(target));
    }
}

fn apply_shortcuts(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();
    let mut failed = Vec::new();
    for shortcut in [
        settings.shortcut_capture_recent.trim(),
        settings.shortcut_open_latest.trim(),
    ] {
        if shortcut.is_empty() {
            continue;
        }
        if let Err(error) = manager.register(shortcut) {
            failed.push(format!("{shortcut}（{error}）"));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("部分快捷键注册失败，可能已被其他软件占用：{}", failed.join("，")))
    }
}

pub fn run() {
    let shortcut_plugin = GlobalShortcutBuilder::new()
        .with_handler(|app, shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let pressed = shortcut.to_string();
            let action = {
                let ctx = app.state::<AppContext>();
                let Ok(state) = ctx.state.lock() else {
                    return;
                };
                if !state.settings.shortcut_capture_recent.is_empty()
                    && pressed.eq_ignore_ascii_case(&state.settings.shortcut_capture_recent)
                {
                    Some("capture-recent")
                } else if !state.settings.shortcut_open_latest.is_empty()
                    && pressed.eq_ignore_ascii_case(&state.settings.shortcut_open_latest)
                {
                    Some("open-latest")
                } else {
                    None
                }
            };
            if let Some(action) = action {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
                let _ = app.emit("recallplay-shortcut", action);
            }
        })
        .build();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(shortcut_plugin)
        .manage(AppContext::default())
        .setup(|app| {
            let settings = settings::load(app.handle()).unwrap_or_else(|error| {
                eprintln!("Could not load RecallPlay settings: {error}");
                AppSettings::default()
            });
            let latest = replay::latest_replay(&settings).unwrap_or(None);
            let ctx = app.state::<AppContext>();
            let mut state = ctx.state.lock().expect("RecallPlay state poisoned");
            state.settings = settings.clone();
            state.latest_replay = latest;
            drop(state);
            ensure_data_dirs(&settings);
            apply_window_theme(app.handle(), &settings.theme);
            if let Err(error) = apply_shortcuts(app.handle(), &settings) {
                eprintln!("{error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_status,
            load_settings,
            save_settings,
            set_retention_locked,
            set_shortcuts_suspended,
            connect_obs,
            get_obs_record_directory,
            detect_obs_path,
            launch_obs,
            toggle_replay_buffer,
            toggle_timeline_recording,
            split_record_file,
            capture_recent_replay,
            list_replays,
            keep_replay,
            delete_replay,
            delete_all_replays,
            open_replay_dir,
            get_timeline,
            run_retention_cleanup,
            keep_segment,
            delete_segment,
            delete_all_segments,
            open_segments_dir
        ])
        .run(tauri::generate_context!())
        .expect("failed to run RecallPlay");
}
