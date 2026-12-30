export type ObsConnectionStatus = "disconnected" | "connected" | "error";

export interface AppSettings {
  obs_host: string;
  obs_port: number;
  obs_password: string;
  recordings_dir: string;
  replay_seconds: number;
  record_full: boolean;
  enable_replay_buffer: boolean;
  recording_active: boolean | null;
  replay_buffer_active: boolean | null;
}

export interface AppStatus {
  obs_status: ObsConnectionStatus;
  session_active: boolean;
  active_session_id: string | null;
  latest_clip: string | null;
  replay_seconds: number;
  record_full: boolean;
  enable_replay_buffer: boolean;
}

export interface CommandResult {
  ok: boolean;
  message: string;
}

export interface SaveSettingsResult extends CommandResult {
  settings: AppSettings;
}

export interface SessionEntry {
  id: string;
  started_at: string | null;
  clip_count: number;
  clips: string[];
}
