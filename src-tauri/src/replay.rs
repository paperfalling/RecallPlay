use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use chrono::{DateTime, Local, SecondsFormat};
use serde::Serialize;

use crate::settings::AppSettings;

const REPLAY_READY_TIMEOUT: Duration = Duration::from_secs(8);
const REPLAY_RETRY_INTERVAL: Duration = Duration::from_millis(250);
const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "mkv", "mov"];

#[derive(Debug, Clone, Serialize)]
pub struct ReplayEntry {
    pub id: String,
    pub path: String,
    pub name: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub saved: bool,
}

pub fn save_temp_replay(
    settings: &AppSettings,
    source_path: &Path,
    replay_seconds: u32,
) -> Result<ReplayEntry, String> {
    let root = settings.replay_path()?;
    let temp_dir = root.join("temp");
    fs::create_dir_all(&temp_dir).map_err(|error| format!("无法创建临时回放目录：{error}"))?;

    let extension = source_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("mp4");
    let filename = format!(
        "{}_replay_{}s.{}",
        Local::now().format("%Y-%m-%d_%H-%M-%S"),
        replay_seconds,
        extension
    );
    let target = next_available_file(temp_dir.join(filename));
    move_file(source_path, &target)?;

    let _ = enforce_temp_limit(&root, settings.max_temp_replays);
    build_entry(&target, false)
}

pub fn list_replays(settings: &AppSettings) -> Result<Vec<ReplayEntry>, String> {
    let root = settings.replay_path()?;
    if !root.is_dir() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    collect_entries(&root.join("saved"), true, &mut entries)?;
    collect_entries(&root.join("temp"), false, &mut entries)?;
    entries.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| right.name.cmp(&left.name))
    });
    Ok(entries)
}

pub fn latest_replay(settings: &AppSettings) -> Result<Option<ReplayEntry>, String> {
    let replays = list_replays(settings)?;
    Ok(replays.into_iter().next())
}

pub fn keep_replay(settings: &AppSettings, path_str: &str) -> Result<ReplayEntry, String> {
    let root = ensure_canonical_dir(&settings.replay_path()?, "回放保存目录")?;
    let temp_dir = root.join("temp");
    let saved_dir = root.join("saved");
    fs::create_dir_all(&saved_dir).map_err(|error| format!("无法创建已保留目录：{error}"))?;
    let saved_dir = fs::canonicalize(&saved_dir).map_err(|error| error.to_string())?;

    let source = fs::canonicalize(PathBuf::from(path_str))
        .map_err(|error| format!("未找到要保留的回放文件：{error}"))?;
    if !source.starts_with(&root) || !source.is_file() {
        return Err("拒绝操作回放保存目录之外的文件。".into());
    }
    if source.starts_with(&saved_dir) {
        return build_entry(&source, true);
    }
    if !source.starts_with(&temp_dir) {
        return Err("该文件不在临时回放目录中。".into());
    }

    let filename = source
        .file_name()
        .ok_or("无效的回放文件名。")?
        .to_os_string();
    let target = next_available_file(saved_dir.join(filename));
    move_file_once(&source, &target).map_err(|error| format!("保留回放失败：{error}"))?;
    build_entry(&target, true)
}

pub fn keep_segment_copy(settings: &AppSettings, path_str: &str) -> Result<ReplayEntry, String> {
    let segments_root = ensure_canonical_dir(&settings.segments_path()?, "分片录像目录")?;
    let source = fs::canonicalize(PathBuf::from(path_str))
        .map_err(|error| format!("未找到要保留的分片文件：{error}"))?;
    if !source.starts_with(&segments_root) || !source.is_file() {
        return Err("拒绝操作分片录像目录之外的文件。".into());
    }

    let saved_dir = settings.replay_path()?.join("saved");
    fs::create_dir_all(&saved_dir).map_err(|error| format!("无法创建已保留目录：{error}"))?;
    let saved_dir = fs::canonicalize(&saved_dir).map_err(|error| error.to_string())?;

    let filename = source
        .file_name()
        .ok_or("无效的分片文件名。")?
        .to_os_string();
    let target = next_available_file(saved_dir.join(filename));
    copy_file_atomic(&source, &target).map_err(|error| format!("保留分片失败：{error}"))?;
    build_entry(&target, true)
}

pub fn delete_replay(settings: &AppSettings, path_str: &str) -> Result<(), String> {
    let root = ensure_canonical_dir(&settings.replay_path()?, "回放保存目录")?;
    let target = fs::canonicalize(PathBuf::from(path_str))
        .map_err(|error| format!("未找到要删除的回放文件：{error}"))?;
    if !target.starts_with(&root) || !target.is_file() {
        return Err("拒绝删除回放保存目录之外的文件。".into());
    }
    fs::remove_file(&target).map_err(|error| format!("删除回放失败：{error}"))
}

pub fn delete_all_replays(settings: &AppSettings, scope: &str) -> Result<usize, String> {
    let root = settings.replay_path()?;
    if !root.is_dir() {
        return Ok(0);
    }
    let canonical_root = ensure_canonical_dir(&root, "回放保存目录")?;
    let subdirs: Vec<&str> = match scope {
        "temp" => vec!["temp"],
        "saved" => vec!["saved"],
        "all" => vec!["temp", "saved"],
        _ => return Err("无效的清理范围。".into()),
    };

    let mut deleted = 0usize;
    for sub in subdirs {
        let dir = canonical_root.join(sub);
        if !dir.is_dir() {
            continue;
        }
        let Ok(canonical_dir) = fs::canonicalize(&dir) else {
            continue;
        };
        if !canonical_dir.starts_with(&canonical_root) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&canonical_dir) else {
            continue;
        };
        for item in entries.flatten() {
            let path = item.path();
            if !is_video_file(&path) {
                continue;
            }
            if let Ok(canonical) = fs::canonicalize(&path) {
                if canonical.starts_with(&canonical_dir)
                    && canonical.is_file()
                    && fs::remove_file(&canonical).is_ok()
                {
                    deleted += 1;
                }
            }
        }
    }
    Ok(deleted)
}

pub fn enforce_temp_limit(root: &Path, max_temp_replays: u32) -> Result<usize, String> {
    if max_temp_replays == 0 {
        return Ok(0);
    }
    let temp_dir = root.join("temp");
    if !temp_dir.is_dir() {
        return Ok(0);
    }
    let canonical_temp =
        fs::canonicalize(&temp_dir).map_err(|error| format!("无法访问临时回放目录：{error}"))?;

    let mut files = Vec::new();
    for item in fs::read_dir(&canonical_temp).map_err(|error| error.to_string())? {
        let item = item.map_err(|error| error.to_string())?;
        let path = item.path();
        if !is_video_file(&path) {
            continue;
        }
        let modified = item
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(UNIX_EPOCH);
        files.push((modified, path));
    }

    if files.len() <= max_temp_replays as usize {
        return Ok(0);
    }

    files.sort_by_key(|(modified, _)| *modified);
    let remove_count = files.len() - max_temp_replays as usize;
    let mut deleted = 0;
    for (_, path) in files.into_iter().take(remove_count) {
        if let Ok(canonical) = fs::canonicalize(&path) {
            if canonical.starts_with(&canonical_temp) && canonical.is_file() {
                if fs::remove_file(&canonical).is_ok() {
                    deleted += 1;
                }
            }
        }
    }
    Ok(deleted)
}

fn collect_entries(
    dir: &Path,
    saved: bool,
    output: &mut Vec<ReplayEntry>,
) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    for item in fs::read_dir(dir).map_err(|error| format!("无法读取回放目录：{error}"))? {
        let item = item.map_err(|error| error.to_string())?;
        let path = item.path();
        if !is_video_file(&path) {
            continue;
        }
        if let Ok(entry) = build_entry(&path, saved) {
            output.push(entry);
        }
    }
    Ok(())
}

fn build_entry(path: &Path, saved: bool) -> Result<ReplayEntry, String> {
    let metadata = fs::metadata(path).map_err(|error| format!("无法读取回放信息：{error}"))?;
    let modified = metadata.modified().unwrap_or(SystemTime::now());
    let created_at: DateTime<Local> = modified.into();
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("replay")
        .to_owned();
    let path_string = path.to_string_lossy().into_owned();
    Ok(ReplayEntry {
        id: format!("{}:{}", if saved { "saved" } else { "temp" }, name),
        path: path_string,
        name,
        created_at: created_at.to_rfc3339_opts(SecondsFormat::Secs, false),
        size_bytes: metadata.len(),
        saved,
    })
}

fn ensure_canonical_dir(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.is_dir() {
        return Err(format!("{label}不存在。"));
    }
    fs::canonicalize(path).map_err(|error| format!("无法访问{label}：{error}"))
}

fn is_video_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            VIDEO_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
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
        .unwrap_or("mp4");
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
            Ok(_) => return Err("OBS 返回的回放路径不是文件。".into()),
            Err(error) if is_retryable_file_error(&error) => last_error = Some(error),
            Err(error) => return Err(format!("无法检查 OBS 回放文件：{error}")),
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
    copy_file_atomic(source, target)?;
    if let Err(error) = fs::remove_file(source) {
        let _ = fs::remove_file(target);
        return Err(error);
    }
    Ok(())
}

fn copy_file_atomic(source: &Path, target: &Path) -> io::Result<()> {
    let temporary = temporary_target(target)?;
    fs::copy(source, &temporary)?;
    if let Err(error) = fs::rename(&temporary, target) {
        let _ = fs::remove_file(&temporary);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "recallplay-replay-{label}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn temp_limit_evicts_oldest_files() {
        let root = temp_root("evict");
        let temp_dir = root.join("temp");
        fs::create_dir_all(&temp_dir).unwrap();
        for index in 0..4 {
            let file = temp_dir.join(format!("clip_{index}.mp4"));
            fs::write(&file, b"video").unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        let deleted = enforce_temp_limit(&root, 2).unwrap();
        assert_eq!(deleted, 2);
        let remaining = fs::read_dir(&temp_dir).unwrap().count();
        assert_eq!(remaining, 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn keep_replay_moves_temp_to_saved() {
        let root = temp_root("keep");
        let temp_dir = root.join("temp");
        fs::create_dir_all(&temp_dir).unwrap();
        let file = temp_dir.join("recent.mp4");
        fs::write(&file, b"video").unwrap();

        let settings = AppSettings {
            replay_dir: root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        };
        let kept = keep_replay(&settings, &file.to_string_lossy()).unwrap();
        assert!(kept.saved);
        assert!(!file.exists());
        assert!(PathBuf::from(&kept.path).is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delete_replay_refuses_outside_path() {
        let root = temp_root("escape");
        let outside_dir = temp_root("outside");
        let outside_file = outside_dir.join("other.mp4");
        fs::write(&outside_file, b"video").unwrap();

        let settings = AppSettings {
            replay_dir: root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        };
        let err = delete_replay(&settings, &outside_file.to_string_lossy()).unwrap_err();
        assert!(err.contains("拒绝删除"));
        assert!(outside_file.exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside_dir);
    }

    #[test]
    fn delete_all_temp_preserves_saved_replays() {
        let root = temp_root("scope");
        let temp_dir = root.join("temp");
        let saved_dir = root.join("saved");
        fs::create_dir_all(&temp_dir).unwrap();
        fs::create_dir_all(&saved_dir).unwrap();
        fs::write(temp_dir.join("t1.mp4"), b"video").unwrap();
        let saved_file = saved_dir.join("s1.mp4");
        fs::write(&saved_file, b"video").unwrap();

        let settings = AppSettings {
            replay_dir: root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        };
        let deleted = delete_all_replays(&settings, "temp").unwrap();
        assert_eq!(deleted, 1);
        assert!(saved_file.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn keep_segment_copy_preserves_source_and_creates_saved_entry() {
        let replay_root = temp_root("keep-seg-replays");
        let segments_root = temp_root("keep-seg-source");
        let seg_file = segments_root.join("seg_001.mp4");
        fs::write(&seg_file, b"segment-data").unwrap();

        let settings = AppSettings {
            replay_dir: replay_root.to_string_lossy().into_owned(),
            segments_dir: segments_root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        };
        let entry = keep_segment_copy(&settings, &seg_file.to_string_lossy()).unwrap();
        assert!(entry.saved);
        assert!(seg_file.exists());
        assert!(PathBuf::from(&entry.path).is_file());
        assert_eq!(fs::read(&entry.path).unwrap(), b"segment-data");
        let _ = fs::remove_dir_all(replay_root);
        let _ = fs::remove_dir_all(segments_root);
    }
}
