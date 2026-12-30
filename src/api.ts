import { invoke } from "@tauri-apps/api/core";
import type { AppSettings, AppStatus, CommandResult, SaveSettingsResult, SessionEntry } from "./types";

export function getAppStatus(): Promise<AppStatus> {
  return invoke("get_app_status");
}

export function loadSettings(): Promise<AppSettings> {
  return invoke("load_settings");
}

export function saveSettings(settings: AppSettings): Promise<SaveSettingsResult> {
  return invoke("save_settings", { settings });
}

export function connectObs(): Promise<CommandResult> {
  return invoke("connect_obs");
}

export function toggleSession(): Promise<CommandResult> {
  return invoke("toggle_session");
}

export function saveReplay(): Promise<CommandResult> {
  return invoke("save_replay");
}

export function openRecordingsDirectory(): Promise<CommandResult> {
  return invoke("open_recordings_directory");
}

export function listSessions(): Promise<SessionEntry[]> {
  return invoke("list_sessions");
}

export function deleteSession(sessionId: string): Promise<CommandResult> {
  return invoke("delete_session", { sessionId });
}
