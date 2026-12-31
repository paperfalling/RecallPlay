use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct AppSettings {
    pub obs_host: String,
    pub obs_port: u16,
    pub obs_password: String,
    pub replay_dir: String,
    pub segments_dir: String,
    pub replay_seconds: u32,
    pub max_temp_replays: u32,
    pub segment_seconds: u32,
    pub retention_minutes: u32,
    pub retention_max_gb: f32,
    pub retention_max_segments: u32,
    pub retention_locked: bool,
    pub poll_interval_seconds: u32,
    pub theme: String,
    pub font_scale: String,
    pub sidebar_collapsed: bool,
    pub shortcut_capture_recent: String,
    pub shortcut_open_latest: String,
    pub obs_exe_path: String,
    pub auto_launch_obs: bool,
    pub minimize_obs_to_tray: bool,
    pub auto_start_replay_buffer: bool,
    pub auto_start_recording: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            obs_host: "127.0.0.1".into(),
            obs_port: 4455,
            obs_password: String::new(),
            replay_dir: default_subdir("Replays"),
            segments_dir: default_subdir("Segments"),
            replay_seconds: 180,
            max_temp_replays: 5,
            segment_seconds: 180,
            retention_minutes: 60,
            retention_max_gb: 10.0,
            retention_max_segments: 60,
            retention_locked: false,
            poll_interval_seconds: 2,
            theme: "light".into(),
            font_scale: "md".into(),
            sidebar_collapsed: false,
            shortcut_capture_recent: String::new(),
            shortcut_open_latest: String::new(),
            obs_exe_path: String::new(),
            auto_launch_obs: false,
            minimize_obs_to_tray: true,
            auto_start_replay_buffer: true,
            auto_start_recording: false,
        }
    }
}

pub fn portable_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            // During dev/cargo run, exe sits under <project>/src-tauri/target/<profile>/
            if let Some(project_root) = exe_dir
                .ancestors()
                .find(|dir| dir.file_name().is_some_and(|name| name == "src-tauri"))
                .and_then(Path::parent)
            {
                return project_root.join("data");
            }
            return exe_dir.join("data");
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("data")
}

fn default_subdir(name: &str) -> String {
    portable_data_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.obs_host.trim().is_empty() {
            return Err("OBS 地址不能为空。".into());
        }
        if self.obs_port == 0 {
            return Err("OBS 端口无效。".into());
        }
        if self.replay_seconds < 15 {
            return Err("内存回放时长至少需要 15 秒。".into());
        }
        if self.replay_dir.trim().is_empty() {
            return Err("回放保存目录不能为空。".into());
        }
        if self.segments_dir.trim().is_empty() {
            return Err("分片录像目录不能为空。".into());
        }
        if self.segment_seconds < 10 {
            return Err("分片间隔至少需要 10 秒。".into());
        }
        if self.retention_max_gb < 0.0 || !self.retention_max_gb.is_finite() {
            return Err("保留容量上限必须是大于等于 0 的有效数字。".into());
        }
        if !(1..=60).contains(&self.poll_interval_seconds) {
            return Err("刷新间隔需要在 1 到 60 秒之间。".into());
        }
        Ok(())
    }

    pub fn replay_path(&self) -> Result<PathBuf, String> {
        resolve_path(&self.replay_dir, "回放保存目录")
    }

    pub fn segments_path(&self) -> Result<PathBuf, String> {
        resolve_path(&self.segments_dir, "分片录像目录")
    }

    pub fn normalize_dirs(&mut self) -> Result<(), String> {
        self.replay_dir = self.replay_path()?.to_string_lossy().into_owned();
        self.segments_dir = self.segments_path()?.to_string_lossy().into_owned();
        Ok(())
    }
}

fn resolve_path(raw: &str, label: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(raw.trim());
    if path.as_os_str().is_empty() {
        return Err(format!("{label}不能为空。"));
    }
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|error| format!("无法解析{label}：{error}"))
    }
}

pub fn load(_app: &AppHandle) -> Result<AppSettings, String> {
    let path = settings_path()?;
    if !path.exists() {
        let mut settings = AppSettings::default();
        settings.normalize_dirs()?;
        return Ok(settings);
    }
    let json = fs::read_to_string(&path).map_err(|error| format!("无法读取设置：{error}"))?;
    let mut settings: AppSettings = serde_json::from_str(&json).unwrap_or_default();
    if settings.replay_dir.trim().is_empty() {
        settings.replay_dir = default_subdir("Replays");
    }
    if settings.segments_dir.trim().is_empty() {
        settings.segments_dir = default_subdir("Segments");
    }
    if settings.replay_seconds < 15 {
        settings.replay_seconds = 180;
    }
    if settings.segment_seconds < 10 {
        settings.segment_seconds = 180;
    }
    if !(1..=60).contains(&settings.poll_interval_seconds) {
        settings.poll_interval_seconds = 2;
    }
    if !matches!(
        settings.theme.as_str(),
        "light" | "sage" | "ocean" | "dark" | "lavender" | "forest"
    ) {
        settings.theme = "light".into();
    }
    if !matches!(settings.font_scale.as_str(), "sm" | "md" | "lg" | "xl") {
        settings.font_scale = "md".into();
    }
    settings.normalize_dirs()?;
    settings.validate()?;
    Ok(settings)
}

pub fn save(_app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    settings.validate()?;
    let path = settings_path()?;
    let json = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(path, json).map_err(|error| format!("无法保存设置：{error}"))
}

fn settings_path() -> Result<PathBuf, String> {
    let directory = portable_data_dir();
    fs::create_dir_all(&directory).map_err(|error| format!("无法创建便携数据目录：{error}"))?;
    Ok(directory.join(Path::new("settings.json")))
}
