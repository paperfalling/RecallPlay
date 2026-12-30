use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use chrono::{Local, SecondsFormat};
use serde::{Deserialize, Serialize};

use crate::settings::AppSettings;

const REPLAY_READY_TIMEOUT: Duration = Duration::from_secs(8);
const REPLAY_RETRY_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionManifest {
    pub game: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub backend: String,
    pub replay_seconds: u32,
    pub clips: Vec<String>,
}

#[derive(Debug, Default)]
pub struct SessionState {
    pub active: bool,
    pub directory: Option<PathBuf>,
    pub latest_clip: Option<PathBuf>,
    pub recording_started_by_app: bool,
    pub replay_buffer_started_by_app: bool,
    manifest: Option<SessionManifest>,
}

impl SessionState {
    pub fn start(&mut self, settings: &AppSettings) -> Result<(), String> {
        if self.active {
            return Err("当前已有正在进行的对局。".into());
        }

        let now = Local::now();
        let root = settings.recordings_path()?;
        let base_name = now.format("%Y-%m-%d_%H-%M").to_string();
        let directory = next_available_directory(&root, &base_name)?;
        fs::create_dir_all(directory.join("clips"))
            .map_err(|error| format!("无法创建对局目录: {error}"))?;

        self.active = true;
        self.directory = Some(directory);
        self.recording_started_by_app = false;
        self.replay_buffer_started_by_app = false;
        self.manifest = Some(SessionManifest {
            game: "general-recording".into(),
            started_at: now.to_rfc3339_opts(SecondsFormat::Secs, false),
            ended_at: None,
            backend: "obs".into(),
            replay_seconds: settings.replay_seconds,
            clips: Vec::new(),
        });
        self.write_manifest()
    }

    pub fn set_output_ownership(
        &mut self,
        recording_started_by_app: bool,
        replay_buffer_started_by_app: bool,
    ) {
        self.recording_started_by_app = recording_started_by_app;
        self.replay_buffer_started_by_app = replay_buffer_started_by_app;
    }

    pub fn finish(&mut self) -> Result<Option<PathBuf>, String> {
        if !self.active {
            return Err("当前没有正在进行的对局。".into());
        }

        if let Some(manifest) = &mut self.manifest {
            manifest.ended_at = Some(Local::now().to_rfc3339_opts(SecondsFormat::Secs, false));
        }
        self.write_manifest()?;
        self.active = false;
        self.recording_started_by_app = false;
        self.replay_buffer_started_by_app = false;
        self.manifest = None;
        Ok(self.directory.take())
    }

    pub fn add_clip(&mut self, replay_path: &Path, replay_seconds: u32) -> Result<PathBuf, String> {
        if !self.active {
            return Err("请先开始对局，再保存回放。".into());
        }
        let directory = self.directory.as_ref().ok_or("当前对局目录不存在。")?;
        let extension = replay_path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("mkv");
        let filename = format!(
            "{}_replay_{}s.{}",
            Local::now().format("%H-%M-%S"),
            replay_seconds,
            extension
        );
        let target = next_available_file(directory.join("clips").join(filename));
        move_file(replay_path, &target)?;

        if let Some(manifest) = &mut self.manifest {
            manifest.clips.push(target.to_string_lossy().into_owned());
        }
        self.latest_clip = Some(target.clone());
        self.write_manifest()?;
        Ok(target)
    }

    fn write_manifest(&self) -> Result<(), String> {
        let directory = self.directory.as_ref().ok_or("当前对局目录不存在。")?;
        let manifest = self.manifest.as_ref().ok_or("当前对局信息不存在。")?;
        let content = serde_json::to_string_pretty(manifest).map_err(|error| error.to_string())?;
        fs::write(directory.join("session.json"), content)
            .map_err(|error| format!("无法写入 session.json: {error}"))
    }
}

fn next_available_directory(root: &Path, base_name: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(root)
        .map_err(|error| format!("Cannot create recordings directory: {error}"))?;
    for suffix in 0..10_000 {
        let name = if suffix == 0 {
            base_name.to_owned()
        } else {
            format!("{base_name}_{suffix:02}")
        };
        let candidate = root.join(name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("Cannot create a new recording session directory.".into())
}

fn next_available_file(target: PathBuf) -> PathBuf {
    if !target.exists() {
        return target;
    }

    let parent = target.parent().unwrap_or_else(|| Path::new(""));
    let stem = target
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("replay");
    let extension = target
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("mkv");
    for suffix in 2..10_000 {
        let candidate = parent.join(format!("{stem}_{suffix}.{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    target
}

fn move_file(source: &Path, target: &Path) -> Result<(), String> {
    if source == target {
        return Ok(());
    }

    let deadline = Instant::now() + REPLAY_READY_TIMEOUT;
    let mut last_size = None;
    let mut last_error = None;
    while Instant::now() < deadline {
        match fs::metadata(source) {
            Ok(metadata) if metadata.is_file() => {
                if last_size == Some(metadata.len()) {
                    match move_file_once(source, target) {
                        Ok(()) => return Ok(()),
                        Err(error) if is_retryable_file_error(&error) => {
                            last_error = Some(error);
                        }
                        Err(error) => {
                            return Err(format!("无法整理 OBS 回放文件：{error}"));
                        }
                    }
                }
                last_size = Some(metadata.len());
            }
            Ok(_) => {
                return Err("OBS 返回的回放路径不是文件。".into());
            }
            Err(error) if is_retryable_file_error(&error) => {
                last_error = Some(error);
            }
            Err(error) => {
                return Err(format!("无法检查 OBS 回放文件：{error}"));
            }
        }
        thread::sleep(REPLAY_RETRY_INTERVAL);
    }

    let detail = last_error
        .map(|error| format!("（最后一次错误：{error}）"))
        .unwrap_or_default();
    Err(format!(
        "等待 OBS 回放文件就绪超时，请确认 OBS 已完成保存后重试。{detail}"
    ))
}

fn move_file_once(source: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(error) if is_cross_device_error(&error) => copy_across_volumes(source, target),
        Err(error) => Err(error),
    }
}

fn copy_across_volumes(source: &Path, target: &Path) -> io::Result<()> {
    let temporary = temporary_target(target)?;
    fs::copy(source, &temporary)?;
    if let Err(error) = fs::rename(&temporary, target) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::remove_file(source) {
        let _ = fs::remove_file(target);
        return Err(error);
    }
    Ok(())
}

fn temporary_target(target: &Path) -> io::Result<PathBuf> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "回放目标目录不存在"))?;
    let filename = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "回放目标文件名无效"))?;
    for suffix in 1..10_000 {
        let candidate = parent.join(format!(".{filename}.recallplay-{suffix}.tmp"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "无法创建临时回放文件",
    ))
}

fn is_cross_device_error(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(17 | 18))
}

fn is_retryable_file_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::PermissionDenied
            | io::ErrorKind::WouldBlock
            | io::ErrorKind::Interrupted
            | io::ErrorKind::TimedOut
    )
}
