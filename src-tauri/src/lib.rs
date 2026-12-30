mod obs;
mod session;
mod settings;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

use obs::{ObsClient, ObsConnectionStatus, ObsError};
use serde::Serialize;
use serde_json::json;
use session::{SessionManifest, SessionState};
use settings::AppSettings;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{
    Builder as GlobalShortcutBuilder, GlobalShortcutExt, ShortcutState,
};

struct AppState {
    obs: Option<ObsClient>,
    obs_status: ObsConnectionStatus,
    recording_active: Option<bool>,
    replay_buffer_active: Option<bool>,
    settings: AppSettings,
    session: SessionState,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            obs: None,
            obs_status: ObsConnectionStatus::Disconnected,
            recording_active: None,
            replay_buffer_active: None,
            settings: AppSettings::default(),
            session: SessionState::default(),
        }
    }
}

#[derive(Debug, Serialize)]
struct AppStatus {
    obs_status: ObsConnectionStatus,
    session_active: bool,
    active_session_id: Option<String>,
    latest_clip: Option<String>,
    replay_seconds: u32,
    record_full: bool,
    enable_replay_buffer: bool,
    recording_active: Option<bool>,
    replay_buffer_active: Option<bool>,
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
struct SessionEntry {
    id: String,
    started_at: Option<String>,
    clip_count: usize,
    clips: Vec<String>,
}

#[tauri::command]
fn get_app_status(state: State<'_, Mutex<AppState>>) -> Result<AppStatus, String> {
    let _ = refresh_obs_output_status(state.inner());
    let state = state.lock().map_err(|error| error.to_string())?;
    let latest_clip = state
        .session
        .latest_clip
        .as_ref()
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned());
    Ok(AppStatus {
        obs_status: state.obs_status,
        session_active: state.session.active,
        active_session_id: active_session_id(&state.session),
        latest_clip,
        replay_seconds: state.settings.replay_seconds,
        record_full: state.settings.record_full,
        enable_replay_buffer: state.settings.enable_replay_buffer,
        recording_active: state.recording_active,
        replay_buffer_active: state.replay_buffer_active,
    })
}

#[tauri::command]
fn load_settings(state: State<'_, Mutex<AppState>>) -> Result<AppSettings, String> {
    Ok(state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    mut settings: AppSettings,
    state: State<'_, Mutex<AppState>>,
) -> Result<SaveSettingsResult, String> {
    settings.validate()?;
    settings.normalize_recordings_dir()?;
    settings.validate()?;
    if state
        .lock()
        .map_err(|error| error.to_string())?
        .session
        .active
    {
        return Err("End the current session before changing settings.".into());
    }
    settings::save(&app, &settings)?;
    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.settings = settings.clone();
    state.obs = None;
    state.obs_status = ObsConnectionStatus::Disconnected;
    state.recording_active = None;
    state.replay_buffer_active = None;
    Ok(SaveSettingsResult {
        ok: true,
        message: "Settings saved.".into(),
        settings,
    })
}

#[tauri::command]
fn connect_obs(state: State<'_, Mutex<AppState>>) -> Result<CommandResult, String> {
    connect_obs_inner(state.inner())
}

fn connect_obs_inner(state: &Mutex<AppState>) -> Result<CommandResult, String> {
    let version = with_obs(state, true, |obs| obs.request("GetVersion", json!({})))?;
    let obs_version = version["obsVersion"].as_str().unwrap_or("unknown version");
    Ok(success(&format!("Connected to OBS {obs_version}.")))
}

// Status polling is allowed to use an existing socket, but it must never create one.
// Reconnection remains an explicit user action such as connect, start, stop, or save replay.
fn refresh_obs_output_status(state: &Mutex<AppState>) -> Result<(), String> {
    let cached_client = {
        let mut state = state.lock().map_err(|error| error.to_string())?;
        state.obs.take()
    };
    let Some(mut client) = cached_client else {
        return Ok(());
    };

    let recording_active = match client.request("GetRecordStatus", json!({})) {
        Ok(response) => response["outputActive"].as_bool(),
        Err(error) => {
            finish_obs_error(state, client, &error)?;
            if !error.is_transport() {
                clear_output_status(state)?;
            }
            return Ok(());
        }
    };
    let replay_buffer_active = match client.request("GetReplayBufferStatus", json!({})) {
        Ok(response) => response["outputActive"].as_bool(),
        Err(error) => {
            finish_obs_error(state, client, &error)?;
            if !error.is_transport() {
                clear_output_status(state)?;
            }
            return Ok(());
        }
    };

    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.obs = Some(client);
    state.obs_status = ObsConnectionStatus::Connected;
    state.recording_active = recording_active;
    state.replay_buffer_active = replay_buffer_active;
    Ok(())
}

fn clear_output_status(state: &Mutex<AppState>) -> Result<(), String> {
    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.recording_active = None;
    state.replay_buffer_active = None;
    Ok(())
}

fn with_obs<T, F>(
    state: &Mutex<AppState>,
    retry_request_after_reconnect: bool,
    mut operation: F,
) -> Result<T, String>
where
    F: FnMut(&mut ObsClient) -> Result<T, ObsError>,
{
    let (settings, cached_client) = {
        let mut state = state.lock().map_err(|error| error.to_string())?;
        (state.settings.clone(), state.obs.take())
    };
    let mut client = match cached_client {
        Some(client) => client,
        None => match ObsClient::connect(&settings) {
            Ok(client) => client,
            Err(error) => {
                mark_obs_error(state)?;
                return Err(error.to_string());
            }
        },
    };

    match operation(&mut client) {
        Ok(value) => {
            cache_obs_client(state, client)?;
            Ok(value)
        }
        Err(error) if error.is_transport() => {
            let mut replacement = match ObsClient::connect(&settings) {
                Ok(client) => client,
                Err(reconnect_error) => {
                    mark_obs_error(state)?;
                    return Err(format!("OBS 连接中断，重新连接失败：{reconnect_error}"));
                }
            };
            if !retry_request_after_reconnect {
                cache_obs_client(state, replacement)?;
                return Err(
                    "OBS 连接在操作中断开，已重新连接。请确认 OBS 状态后重试该操作。".into(),
                );
            }
            match operation(&mut replacement) {
                Ok(value) => {
                    cache_obs_client(state, replacement)?;
                    Ok(value)
                }
                Err(error) => {
                    finish_obs_error(state, replacement, &error)?;
                    Err(error.to_string())
                }
            }
        }
        Err(error) => {
            finish_obs_error(state, client, &error)?;
            Err(error.to_string())
        }
    }
}

fn cache_obs_client(state: &Mutex<AppState>, client: ObsClient) -> Result<(), String> {
    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.obs = Some(client);
    state.obs_status = ObsConnectionStatus::Connected;
    Ok(())
}

fn finish_obs_error(
    state: &Mutex<AppState>,
    client: ObsClient,
    error: &ObsError,
) -> Result<(), String> {
    if error.is_transport() {
        mark_obs_error(state)
    } else {
        cache_obs_client(state, client)
    }
}

fn mark_obs_error(state: &Mutex<AppState>) -> Result<(), String> {
    let mut state = state.lock().map_err(|error| error.to_string())?;
    state.obs = None;
    state.obs_status = ObsConnectionStatus::Error;
    state.recording_active = None;
    state.replay_buffer_active = None;
    Ok(())
}

fn obs_request(
    state: &Mutex<AppState>,
    request_type: &'static str,
    request_data: serde_json::Value,
    retry_after_reconnect: bool,
) -> Result<serde_json::Value, String> {
    with_obs(state, retry_after_reconnect, |obs| {
        obs.request(request_type, request_data.clone())
    })
}

#[tauri::command]
fn toggle_session(state: State<'_, Mutex<AppState>>) -> Result<CommandResult, String> {
    toggle_session_inner(state.inner())
}

fn toggle_session_inner(state: &Mutex<AppState>) -> Result<CommandResult, String> {
    let (settings, active, recording_owned, replay_owned) = {
        let state = state.lock().map_err(|error| error.to_string())?;
        (
            state.settings.clone(),
            state.session.active,
            state.session.recording_started_by_app,
            state.session.replay_buffer_started_by_app,
        )
    };

    if active {
        let mut stop_errors = Vec::new();
        if recording_owned || replay_owned {
            if replay_owned {
                if let Err(error) = obs_request(state, "StopReplayBuffer", json!({}), true) {
                    stop_errors.push(format!("回放缓存：{error}"));
                }
            }
            if recording_owned {
                if let Err(error) = obs_request(state, "StopRecord", json!({}), true) {
                    stop_errors.push(format!("整局录制：{error}"));
                }
            }
        }

        let directory = state
            .lock()
            .map_err(|error| error.to_string())?
            .session
            .finish()?;
        if stop_errors.is_empty() {
            let location = directory
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "the selected recordings directory".into());
            return Ok(success(&format!(
                "Session ended. Clips are in {}.",
                location
            )));
        }
        return Err(format!(
            "Session was closed, but RecallPlay could not stop one or more OBS outputs: {}",
            stop_errors.join("; ")
        ));
    }

    settings.validate()?;
    let recording_owned = if settings.record_full {
        let recording_active = obs_request(state, "GetRecordStatus", json!({}), true)?
            ["outputActive"]
            .as_bool()
            .unwrap_or(false);
        if recording_active {
            false
        } else {
            obs_request(state, "StartRecord", json!({}), false)?;
            true
        }
    } else {
        false
    };

    let replay_owned = if settings.enable_replay_buffer {
        let replay_active = obs_request(state, "GetReplayBufferStatus", json!({}), true)?
            ["outputActive"]
            .as_bool()
            .unwrap_or(false);
        if replay_active {
            false
        } else if let Err(error) = obs_request(state, "StartReplayBuffer", json!({}), false) {
            if recording_owned {
                let _ = obs_request(state, "StopRecord", json!({}), true);
            }
            return Err(error);
        } else {
            true
        }
    } else {
        false
    };

    let mut app_state = state.lock().map_err(|error| error.to_string())?;
    if let Err(error) = app_state.session.start(&settings) {
        drop(app_state);
        if replay_owned {
            let _ = obs_request(state, "StopReplayBuffer", json!({}), true);
        }
        if recording_owned {
            let _ = obs_request(state, "StopRecord", json!({}), true);
        }
        return Err(error);
    }
    app_state.obs_status = ObsConnectionStatus::Connected;
    app_state
        .session
        .set_output_ownership(recording_owned, replay_owned);
    let ownership = match (recording_owned, replay_owned) {
        (true, true) => "RecallPlay started recording and replay buffer.",
        (true, false) => "RecallPlay started recording. The replay buffer was already active or disabled.",
        (false, true) => "RecallPlay started the replay buffer. Recording was already active or disabled.",
        (false, false) => "RecallPlay is using OBS outputs that were already active, or the selected modes are disabled.",
    };
    Ok(success(&format!("Session started. {ownership}")))
}

#[tauri::command]
fn save_replay(state: State<'_, Mutex<AppState>>) -> Result<CommandResult, String> {
    save_replay_inner(state.inner())
}

fn save_replay_inner(state: &Mutex<AppState>) -> Result<CommandResult, String> {
    let settings = {
        let state = state.lock().map_err(|error| error.to_string())?;
        if !state.session.active {
            return Err("Start a session before saving instant replay.".into());
        }
        if !state.settings.enable_replay_buffer {
            return Err("Instant replay is disabled in settings.".into());
        }
        state.settings.clone()
    };

    let event = with_obs(state, false, |obs| {
        obs.request_until_event("SaveReplayBuffer", json!({}), "ReplayBufferSaved")
    })?;
    let replay_path = event["savedReplayPath"]
        .as_str()
        .ok_or("OBS did not return the saved replay path.")?;
    let clip = state
        .lock()
        .map_err(|error| error.to_string())?
        .session
        .add_clip(&PathBuf::from(replay_path), settings.replay_seconds)?;
    Ok(success(&format!("Saved replay: {}", clip.display())))
}

#[tauri::command]
fn open_recordings_directory(state: State<'_, Mutex<AppState>>) -> Result<CommandResult, String> {
    let settings = state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    let root = settings.recordings_path()?;
    fs::create_dir_all(&root).map_err(|error| format!("无法创建回放保存目录：{error}"))?;
    let root = fs::canonicalize(&root).map_err(|error| format!("无法访问回放保存目录：{error}"))?;

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&root)
            .spawn()
            .map_err(|error| format!("无法打开回放保存目录：{error}"))?;
        Ok(success("Opened recordings directory."))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = root;
        Err("当前平台不支持打开回放保存目录。".into())
    }
}

fn open_latest_replay_inner(state: &Mutex<AppState>) -> Result<CommandResult, String> {
    let mut state = state.lock().map_err(|error| error.to_string())?;
    if state
        .session
        .latest_clip
        .as_ref()
        .is_some_and(|path| path.is_file())
    {
        return Ok(success("Opened the latest replay."));
    }
    let latest = find_latest_clip(&state.settings)?;
    state.session.latest_clip = latest;
    if state.session.latest_clip.is_some() {
        Ok(success("Opened the latest replay."))
    } else {
        Err("No saved replay is available yet.".into())
    }
}

#[tauri::command]
fn list_sessions(state: State<'_, Mutex<AppState>>) -> Result<Vec<SessionEntry>, String> {
    let settings = state
        .lock()
        .map_err(|error| error.to_string())?
        .settings
        .clone();
    read_sessions(&settings)
}

fn read_sessions(settings: &AppSettings) -> Result<Vec<SessionEntry>, String> {
    let root = settings.recordings_path()?;
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let mut sessions = Vec::new();
    for entry in fs::read_dir(&root).map_err(|error| format!("Cannot read recordings: {error}"))? {
        let entry = entry.map_err(|error| format!("Cannot read recording entry: {error}"))?;
        if !entry
            .file_type()
            .map_err(|error| format!("Cannot inspect recording entry: {error}"))?
            .is_dir()
        {
            continue;
        }
        let directory = entry.path();
        let manifest_path = directory.join("session.json");
        let Ok(content) = fs::read_to_string(manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<SessionManifest>(&content) else {
            continue;
        };
        let clips_dir = directory.join("clips");
        let clips = manifest
            .clips
            .into_iter()
            .map(PathBuf::from)
            .filter(|clip| clip.is_file() && clip.starts_with(&clips_dir))
            .map(|clip| clip.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        sessions.push(SessionEntry {
            id: entry.file_name().to_string_lossy().into_owned(),
            started_at: Some(manifest.started_at),
            clip_count: clips.len(),
            clips,
        });
    }
    sessions.sort_by(|left, right| right.id.cmp(&left.id));
    Ok(sessions)
}

fn find_latest_clip(settings: &AppSettings) -> Result<Option<PathBuf>, String> {
    for session in read_sessions(settings)? {
        if let Some(clip) = session.clips.last() {
            return Ok(Some(PathBuf::from(clip)));
        }
    }
    Ok(None)
}

#[tauri::command]
fn delete_session(
    session_id: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<CommandResult, String> {
    if !is_session_id(&session_id) {
        return Err("Invalid session identifier.".into());
    }
    let (settings, active_session) = {
        let state = state.lock().map_err(|error| error.to_string())?;
        let active_session = active_session_id(&state.session);
        (state.settings.clone(), active_session)
    };
    let target = delete_session_directory(&settings, &session_id, active_session)?;

    let mut state = state.lock().map_err(|error| error.to_string())?;
    if state
        .session
        .latest_clip
        .as_ref()
        .is_some_and(|clip| clip.starts_with(&target))
    {
        state.session.latest_clip = find_latest_clip(&state.settings)?;
    }
    Ok(success("Session deleted."))
}

fn active_session_id(session: &SessionState) -> Option<String> {
    if !session.active {
        return None;
    }
    session.directory.as_ref().and_then(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    })
}

fn delete_session_directory(
    settings: &AppSettings,
    session_id: &str,
    active_session: Option<String>,
) -> Result<PathBuf, String> {
    if active_session.as_deref() == Some(session_id) {
        return Err("Cannot delete the active session.".into());
    }

    let root = fs::canonicalize(settings.recordings_path()?)
        .map_err(|error| format!("Cannot resolve recordings directory: {error}"))?;
    let target = fs::canonicalize(root.join(&session_id))
        .map_err(|error| format!("Recording session not found: {error}"))?;
    if !target.starts_with(&root) || !target.is_dir() {
        return Err("Refusing to delete a path outside the recordings directory.".into());
    }
    fs::remove_dir_all(&target).map_err(|error| format!("Cannot delete session: {error}"))?;
    Ok(target)
}

fn is_session_id(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains(['\\', '/'])
        && Path::new(value).components().count() == 1
}

fn success(message: &str) -> CommandResult {
    CommandResult {
        ok: true,
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    fn test_settings(root: &Path) -> AppSettings {
        AppSettings {
            recordings_dir: root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn finished_session_can_be_deleted() {
        let root = std::env::temp_dir().join(format!(
            "recallplay-delete-session-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system time should be after Unix epoch")
                .as_nanos()
        ));
        let settings = test_settings(&root);
        let mut session = SessionState::default();

        session.start(&settings).expect("session should start");
        let directory = session
            .directory
            .clone()
            .expect("session should have a directory");
        let session_id = directory
            .file_name()
            .and_then(|name| name.to_str())
            .expect("session directory should have a UTF-8 name")
            .to_owned();

        session.finish().expect("session should finish");
        assert!(session.directory.is_none());
        delete_session_directory(&settings, &session_id, active_session_id(&session))
            .expect("a finished session should be deletable");

        assert!(!directory.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn active_session_cannot_be_deleted() {
        let root = std::env::temp_dir().join(format!(
            "recallplay-active-session-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system time should be after Unix epoch")
                .as_nanos()
        ));
        let settings = test_settings(&root);
        let mut session = SessionState::default();

        session.start(&settings).expect("session should start");
        let directory = session
            .directory
            .clone()
            .expect("session should have a directory");
        let session_id = directory
            .file_name()
            .and_then(|name| name.to_str())
            .expect("session directory should have a UTF-8 name")
            .to_owned();

        let error = delete_session_directory(&settings, &session_id, active_session_id(&session))
            .expect_err("an active session must not be deletable");

        assert_eq!(error, "Cannot delete the active session.");
        assert!(directory.is_dir());
        let _ = fs::remove_dir_all(root);
    }
}

pub fn run() {
    let shortcut_plugin = GlobalShortcutBuilder::new()
        .with_handler(|app, shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let app = app.clone();
            let shortcut = shortcut.to_string();
            std::thread::spawn(move || {
                let state = app.state::<Mutex<AppState>>();
                let result = match shortcut.as_str() {
                    "F8" => save_replay_inner(state.inner()),
                    "F9" => open_latest_replay_inner(state.inner()),
                    "F10" => toggle_session_inner(state.inner()),
                    _ => Ok(success("")),
                };
                if result.is_ok() && matches!(shortcut.as_str(), "F8" | "F9") {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                    let _ = app.emit("show-replay", ());
                }
                if let Err(error) = result {
                    eprintln!("RecallPlay shortcut {shortcut} failed: {error}");
                }
            });
        })
        .build();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(shortcut_plugin)
        .manage(Mutex::new(AppState::default()))
        .setup(|app| {
            let settings = settings::load(app.handle()).unwrap_or_else(|error| {
                eprintln!("Could not load RecallPlay settings: {error}");
                AppSettings::default()
            });
            let latest_clip = find_latest_clip(&settings).unwrap_or_else(|error| {
                eprintln!("Could not scan saved replays: {error}");
                None
            });
            let app_state = app.state::<Mutex<AppState>>();
            let mut state = app_state.lock().expect("RecallPlay app state poisoned");
            state.settings = settings;
            state.session.latest_clip = latest_clip;
            drop(state);
            for shortcut in ["F8", "F9", "F10"] {
                if let Err(error) = app.global_shortcut().register(shortcut) {
                    eprintln!("Could not register global shortcut {shortcut}: {error}");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_status,
            load_settings,
            save_settings,
            connect_obs,
            toggle_session,
            save_replay,
            open_recordings_directory,
            list_sessions,
            delete_session
        ])
        .run(tauri::generate_context!())
        .expect("failed to run RecallPlay");
}
