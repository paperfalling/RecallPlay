export type ObsConnectionStatus = "disconnected" | "connected" | "error";
export type ThemeMode = "light" | "dark";
export type FontScale = "sm" | "md" | "lg" | "xl";
export type PageId = "home" | "saved" | "settings";

export interface AppSettings {
  obs_host: string;
  obs_port: number;
  obs_password: string;
  replay_dir: string;
  segments_dir: string;
  replay_seconds: number;
  max_temp_replays: number;
  enable_replay_buffer: boolean;
  enable_timeline_recording: boolean;
  segment_seconds: number;
  retention_minutes: number;
  retention_max_gb: number;
  retention_max_segments: number;
  retention_locked: boolean;
  poll_interval_seconds: number;
  theme: ThemeMode;
  font_scale: FontScale;
}

export interface ReplayEntry {
  id: string;
  path: string;
  name: string;
  created_at: string;
  size_bytes: number;
  saved: boolean;
}

export interface TimelineSegment {
  id: string;
  path: string;
  name: string;
  timestamp: string;
  modified_epoch_ms: number;
  size_bytes: number;
  in_progress: boolean;
}

export interface TimelineSnapshot {
  segments: TimelineSegment[];
  total_bytes: number;
  total_duration_estimate_secs: number;
  segment_count: number;
  sealed_count: number;
  locked: boolean;
  retention_minutes: number;
  retention_max_gb: number;
  retention_max_segments: number;
}

export interface AppStatus {
  obs_status: ObsConnectionStatus;
  recording_active: boolean | null;
  replay_buffer_active: boolean | null;
  recording_started_by_app: boolean;
  replay_buffer_started_by_app: boolean;
  latest_replay: ReplayEntry | null;
  replay_seconds: number;
  retention_locked: boolean;
}

export interface CommandResult {
  ok: boolean;
  message: string;
}

export interface SaveSettingsResult extends CommandResult {
  settings: AppSettings;
}

export interface CaptureReplayResult extends CommandResult {
  replay: ReplayEntry;
}

export interface KeepReplayResult extends CommandResult {
  replay: ReplayEntry;
}

export interface CleanupResult extends CommandResult {
  deleted_count: number;
  timeline: TimelineSnapshot;
}

export type PlayerTarget =
  | { kind: "replay"; entry: ReplayEntry }
  | { kind: "segment"; segment: TimelineSegment; segments: TimelineSegment[] };
