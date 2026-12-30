use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppSettings {
    pub obs_host: String,
    pub obs_port: u16,
    pub obs_password: String,
    pub recordings_dir: String,
    pub replay_seconds: u32,
    #[serde(default = "default_true")]
    pub record_full: bool,
    #[serde(default = "default_true")]
    pub enable_replay_buffer: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            obs_host: "127.0.0.1".into(),
            obs_port: 4455,
            obs_password: String::new(),
            recordings_dir: default_recordings_dir(),
            replay_seconds: 300,
            record_full: true,
            enable_replay_buffer: true,
        }
    }
}

fn default_recordings_dir() -> String {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|home| home.join("Videos").join("RecallPlay").join("Recordings"))
        .unwrap_or_else(|| PathBuf::from("Recordings"))
        .to_string_lossy()
        .into_owned()
}

impl AppSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.obs_host.trim().is_empty() {
            return Err("OBS host cannot be empty.".into());
        }
        if self.replay_seconds < 30 {
            return Err("Replay Buffer must be at least 30 seconds.".into());
        }
        if self.recordings_dir.trim().is_empty() {
            return Err("Recordings directory cannot be empty.".into());
        }
        if !self.record_full && !self.enable_replay_buffer {
            return Err("Enable full recording, instant replay, or both.".into());
        }
        Ok(())
    }

    pub fn recordings_path(&self) -> Result<PathBuf, String> {
        let path = PathBuf::from(&self.recordings_dir);
        if path.is_absolute() {
            Ok(path)
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .map_err(|error| format!("Cannot resolve recordings directory: {error}"))
        }
    }

    pub fn normalize_recordings_dir(&mut self) -> Result<(), String> {
        self.recordings_dir = self.recordings_path()?.to_string_lossy().into_owned();
        Ok(())
    }
}

pub fn load(app: &AppHandle) -> Result<AppSettings, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        let mut settings = AppSettings::default();
        settings.normalize_recordings_dir()?;
        return Ok(settings);
    }
    let json =
        fs::read_to_string(&path).map_err(|error| format!("Cannot read settings: {error}"))?;
    let mut settings: AppSettings = serde_json::from_str(&json)
        .map_err(|error| format!("Settings file is invalid: {error}"))?;
    settings.validate()?;
    let original_directory = settings.recordings_dir.clone();
    if settings.recordings_dir == "Recordings" {
        settings.recordings_dir = default_recordings_dir();
    }
    settings.normalize_recordings_dir()?;
    if settings.recordings_dir != original_directory {
        save(app, &settings)?;
    }
    Ok(settings)
}

pub fn save(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    settings.validate()?;
    let path = settings_path(app)?;
    let json = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    fs::write(path, json).map_err(|error| format!("Cannot save settings: {error}"))
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("Cannot get app config directory: {error}"))?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Cannot create app config directory: {error}"))?;
    Ok(directory.join(Path::new("settings.json")))
}
