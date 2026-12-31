import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  AppStatus,
  CaptureReplayResult,
  CleanupResult,
  CommandResult,
  KeepReplayResult,
  ReplayEntry,
  SaveSettingsResult,
  TimelineSnapshot,
} from "./types";

export function getAppStatus(): Promise<AppStatus> {
  return invoke("get_app_status");
}

export function loadSettings(): Promise<AppSettings> {
  return invoke("load_settings");
}

export function saveSettings(settings: AppSettings): Promise<SaveSettingsResult> {
  return invoke("save_settings", { settings });
}

export function setRetentionLocked(locked: boolean): Promise<SaveSettingsResult> {
  return invoke("set_retention_locked", { locked });
}

export function setShortcutsSuspended(suspended: boolean): Promise<void> {
  return invoke("set_shortcuts_suspended", { suspended });
}

export function connectObs(): Promise<CommandResult> {
  return invoke("connect_obs");
}

export function getObsRecordDirectory(): Promise<string> {
  return invoke("get_obs_record_directory");
}

export function detectObsPath(): Promise<string> {
  return invoke("detect_obs_path");
}

export function launchObs(): Promise<CommandResult> {
  return invoke("launch_obs");
}

export function toggleReplayBuffer(): Promise<CommandResult> {
  return invoke("toggle_replay_buffer");
}

export function toggleTimelineRecording(): Promise<CommandResult> {
  return invoke("toggle_timeline_recording");
}

export function splitRecordFile(): Promise<CommandResult> {
  return invoke("split_record_file");
}

export function captureRecentReplay(): Promise<CaptureReplayResult> {
  return invoke("capture_recent_replay");
}

export function listReplays(): Promise<ReplayEntry[]> {
  return invoke("list_replays");
}

export function keepReplay(path: string): Promise<KeepReplayResult> {
  return invoke("keep_replay", { path });
}

export function deleteReplay(path: string): Promise<CommandResult> {
  return invoke("delete_replay", { path });
}

export function deleteAllReplays(scope: "temp" | "saved" | "all"): Promise<CommandResult> {
  return invoke("delete_all_replays", { scope });
}

export function openReplayDir(): Promise<CommandResult> {
  return invoke("open_replay_dir");
}

export function getTimeline(): Promise<TimelineSnapshot> {
  return invoke("get_timeline");
}

export function runRetentionCleanup(): Promise<CleanupResult> {
  return invoke("run_retention_cleanup");
}

export function keepSegment(path: string): Promise<KeepReplayResult> {
  return invoke("keep_segment", { path });
}

export function deleteSegment(path: string): Promise<CleanupResult> {
  return invoke("delete_segment", { path });
}

export function deleteAllSegments(): Promise<CleanupResult> {
  return invoke("delete_all_segments");
}

export function openSegmentsDir(): Promise<CommandResult> {
  return invoke("open_segments_dir");
}
