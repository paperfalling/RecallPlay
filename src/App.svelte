<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { formatClockTime } from "./lib/format";
  import {
    captureRecentReplay,
    connectObs,
    deleteAllReplays,
    deleteAllSegments,
    deleteReplay,
    deleteSegment,
    detectObsPath,
    getAppStatus,
    getObsRecordDirectory,
    getTimeline,
    keepReplay,
    launchObs,
    listReplays,
    loadSettings,
    openReplayDir,
    openSegmentsDir,
    runRetentionCleanup,
    saveSettings,
    setRetentionLocked,
    splitRecordFile,
    toggleReplayBuffer,
    toggleTimelineRecording,
  } from "./api";
  import ReplayPlayer from "./lib/ReplayPlayer.svelte";
  import SavedReplaysPage from "./lib/SavedReplaysPage.svelte";
  import SettingsPage from "./lib/SettingsPage.svelte";
  import Sidebar from "./lib/Sidebar.svelte";
  import TimelineView from "./lib/TimelineView.svelte";
  import type {
    AppSettings,
    AppStatus,
    FontScale,
    PageId,
    PlayerTarget,
    ReplayEntry,
    ThemeMode,
    TimelineSegment,
    TimelineSnapshot,
  } from "./types";

  let activePage = $state<PageId>("home");
  let sidebarCollapsed = $state(false);
  let theme = $state<ThemeMode>("light");
  let fontScale = $state<FontScale>("md");
  let busy = $state(false);
  let message = $state("");
  let isError = $state(false);
  let toastTimer: number | undefined;

  let status = $state<AppStatus>({
    obs_status: "disconnected",
    recording_active: null,
    replay_buffer_active: null,
    latest_replay: null,
    replay_seconds: 180,
    retention_locked: false,
  });

  let settings = $state<AppSettings>({
    obs_host: "127.0.0.1",
    obs_port: 4455,
    obs_password: "",
    replay_dir: "",
    segments_dir: "",
    replay_seconds: 180,
    max_temp_replays: 5,
    segment_seconds: 180,
    retention_minutes: 60,
    retention_max_gb: 10,
    retention_max_segments: 60,
    retention_locked: false,
    poll_interval_seconds: 2,
    theme: "light",
    font_scale: "md",
    shortcut_capture_recent: "",
    shortcut_open_latest: "",
    obs_exe_path: "",
    auto_launch_obs: false,
    minimize_obs_to_tray: true,
    auto_start_replay_buffer: true,
    auto_start_recording: false,
  });

  let replays = $state<ReplayEntry[]>([]);
  let timeline = $state<TimelineSnapshot | null>(null);
  let playerTarget = $state<PlayerTarget | null>(null);

  const replayMinutesLabel = $derived(
    status.replay_seconds % 60 === 0
      ? `${status.replay_seconds / 60} 分钟`
      : `${status.replay_seconds} 秒`
  );

  $effect(() => {
    document.documentElement.dataset.theme = theme;
  });

  $effect(() => {
    document.documentElement.dataset.fontSize = fontScale;
  });

  function clearFeedback() {
    if (toastTimer !== undefined) {
      window.clearTimeout(toastTimer);
      toastTimer = undefined;
    }
    message = "";
    isError = false;
  }

  function setFeedback(text: string, error = false) {
    if (toastTimer !== undefined) {
      window.clearTimeout(toastTimer);
      toastTimer = undefined;
    }
    message = text;
    isError = error;
    if (!error && text) {
      toastTimer = window.setTimeout(() => {
        toastTimer = undefined;
        message = "";
      }, 2400);
    }
  }

  function errorMessage(error: unknown) {
    return error instanceof Error ? error.message : String(error);
  }

  async function refreshStatus() {
    const prev = status.obs_status;
    status = await getAppStatus();
    if (prev === "connected" && status.obs_status === "error") {
      setFeedback("与 OBS 的连接已断开，请检查 OBS 状态后在设置中重新连接。", true);
    }
  }

  async function refreshReplays() {
    replays = await listReplays();
  }

  async function refreshTimeline() {
    timeline = await getTimeline();
  }

  function handleNavigate(page: PageId) {
    activePage = page;
    if (page === "home") {
      void refreshTimeline().catch(() => {});
    } else if (page === "saved") {
      void refreshReplays().catch(() => {});
    }
  }

  async function runAction<T>(
    action: () => Promise<T>,
    onSuccess?: (result: T) => void | Promise<void>
  ) {
    busy = true;
    try {
      const result = await action();
      if (onSuccess) await onSuccess(result);
    } catch (error) {
      setFeedback(errorMessage(error), true);
    } finally {
      try {
        await refreshStatus();
      } catch {
        // ignore secondary poll failure
      }
      busy = false;
    }
  }

  async function handleCaptureRecent() {
    await runAction(captureRecentReplay, async (result) => {
      setFeedback(result.message);
      await refreshReplays();
      playerTarget = { kind: "replay", entry: result.replay };
    });
  }

  function handleOpenLatestReplay() {
    if (status.latest_replay) {
      playerTarget = { kind: "replay", entry: status.latest_replay };
    }
  }

  function handlePlaySegment(segment: TimelineSegment) {
    if (!timeline) return;
    playerTarget = { kind: "segment", segment, segments: timeline.segments };
  }

  async function handleKeepReplay(entry: ReplayEntry) {
    await runAction(
      () => keepReplay(entry.path),
      async (result) => {
        setFeedback(result.message);
        await refreshReplays();
        if (playerTarget?.kind === "replay" && playerTarget.entry.path === entry.path) {
          playerTarget = { kind: "replay", entry: result.replay };
        }
      }
    );
  }

  async function handleDeleteReplay(entry: ReplayEntry) {
    if (!window.confirm(`永久删除回放「${entry.name}」？`)) return;
    await runAction(
      () => deleteReplay(entry.path),
      async (result) => {
        if (playerTarget?.kind === "replay" && playerTarget.entry.path === entry.path) {
          playerTarget = null;
        }
        setFeedback(result.message);
        await refreshReplays();
      }
    );
  }

  async function handleDeleteAllReplays(scope: "temp" | "saved" | "all") {
    const label = scope === "temp" ? "所有临时回放" : scope === "saved" ? "所有已保留回放" : "全部回放（含已保留和临时）";
    if (!window.confirm(`永久删除${label}？此操作不可撤销。`)) return;
    await runAction(
      () => deleteAllReplays(scope),
      async (result) => {
        setFeedback(result.message);
        await refreshReplays();
      }
    );
  }

  async function handleDeleteSegment(segment: TimelineSegment) {
    if (!window.confirm(`永久删除分片「${segment.name}」？`)) return;
    await runAction(
      () => deleteSegment(segment.path),
      (result) => {
        if (playerTarget?.kind === "segment" && playerTarget.segment.path === segment.path) {
          playerTarget = null;
        }
        timeline = result.timeline;
        setFeedback(result.message);
      }
    );
  }

  async function handleDeleteAllSegments() {
    if (!window.confirm("永久删除所有已封口的分片录像？正在写入的分片会被跳过。")) return;
    await runAction(deleteAllSegments, (result) => {
      timeline = result.timeline;
      setFeedback(result.message);
    });
  }

  async function handleToggleTheme() {
    const nextTheme: ThemeMode = theme === "dark" ? "light" : "dark";
    theme = nextTheme;
    settings = { ...settings, theme: nextTheme };
    await handleSaveSettings(settings);
  }

  async function handleChangeFontScale(scale: FontScale) {
    fontScale = scale;
    settings = { ...settings, font_scale: scale };
    await handleSaveSettings(settings);
  }

  async function handleSaveSettings(next: AppSettings) {
    try {
      const result = await saveSettings(next);
      settings = result.settings;
      setFeedback(result.message);
      await Promise.all([refreshStatus(), refreshReplays(), refreshTimeline()]);
    } catch (error) {
      setFeedback(errorMessage(error), true);
    }
  }

  async function handleToggleLock() {
    await runAction(
      () => setRetentionLocked(!status.retention_locked),
      async (result) => {
        settings = result.settings;
        setFeedback(result.message);
        await refreshTimeline();
      }
    );
  }

  async function handleCleanup() {
    await runAction(runRetentionCleanup, (result) => {
      timeline = result.timeline;
      setFeedback(result.message);
    });
  }

  async function handleReadObsDir(): Promise<string | null> {
    try {
      const dir = await getObsRecordDirectory();
      setFeedback("已读取 OBS 录像目录。");
      return dir;
    } catch (error) {
      setFeedback(errorMessage(error), true);
      return null;
    }
  }

  async function handleDetectObsPath(): Promise<string | null> {
    try {
      const path = await detectObsPath();
      setFeedback("已找到 OBS 程序路径。");
      return path;
    } catch (error) {
      setFeedback(errorMessage(error), true);
      return null;
    }
  }

  async function handleLaunchObs() {
    await runAction(launchObs, (res) => setFeedback(res.message));
  }

  $effect(() => {
    const seconds = Math.max(1, Math.min(60, Number(settings.poll_interval_seconds) || 2));
    const poll = window.setInterval(() => {
      void refreshStatus().catch(() => {});
      void refreshTimeline().catch(() => {});
    }, seconds * 1000);
    return () => {
      window.clearInterval(poll);
    };
  });

  onMount(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && playerTarget) {
        playerTarget = null;
      }
    };
    window.addEventListener("keydown", onKeyDown);

    let unlistenShortcut: (() => void) | undefined;
    listen<string>("recallplay-shortcut", (event) => {
      if (event.payload === "capture-recent") {
        if (!busy) void handleCaptureRecent();
      } else if (event.payload === "open-latest") {
        handleOpenLatestReplay();
      }
    }).then((dispose) => {
      unlistenShortcut = dispose;
    });

    void (async () => {
      try {
        settings = await loadSettings();
        theme = settings.theme === "dark" ? "dark" : "light";
        if (
          settings.font_scale === "sm" ||
          settings.font_scale === "md" ||
          settings.font_scale === "lg" ||
          settings.font_scale === "xl"
        ) {
          fontScale = settings.font_scale;
        }
        await Promise.all([refreshStatus(), refreshReplays(), refreshTimeline()]);
        if (settings.auto_launch_obs && status.obs_status !== "connected") {
          void handleLaunchObs();
        }
      } catch (error) {
        setFeedback(errorMessage(error), true);
      }
    })();

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      unlistenShortcut?.();
    };
  });
</script>

<div class="app-layout" class:sidebar-collapsed={sidebarCollapsed}>
  <Sidebar
    {activePage}
    collapsed={sidebarCollapsed}
    {theme}
    {status}
    {busy}
    onNavigate={handleNavigate}
    onToggleCollapse={() => (sidebarCollapsed = !sidebarCollapsed)}
    onToggleTheme={handleToggleTheme}
    onToggleLock={handleToggleLock}
  />

  <main class="main-area">
    <div class="page-container" class:home-page={activePage === "home"}>
      {#if activePage === "home"}
        <div class="page-header home-header">
          <h1>回看工作台</h1>
          <div class="control-row home-quick-controls">
            {#if status.obs_status !== "connected"}
              <button disabled={busy} onclick={handleLaunchObs}>启动 OBS</button>
            {/if}
            <button
              class={status.obs_status === "connected" ? "" : "primary"}
              disabled={busy}
              onclick={() => runAction(connectObs, (res) => setFeedback(res.message))}
            >
              {status.obs_status === "connected" ? "已连接 OBS" : "连接 OBS"}
            </button>
            <button
              class={status.replay_buffer_active ? "is-active-control" : ""}
              disabled={busy}
              onclick={() =>
                runAction(toggleReplayBuffer, (res) => setFeedback(res.message))}
            >
              {status.replay_buffer_active ? "停止回放缓存" : "启动回放缓存"}
            </button>
            <button
              class={status.recording_active ? "is-active-control" : ""}
              disabled={busy}
              onclick={() =>
                runAction(toggleTimelineRecording, (res) => setFeedback(res.message))}
            >
              {status.recording_active ? "停止分片录制" : "启动分片录制"}
            </button>
          </div>
        </div>

        <section class="card hero-card home-hero" aria-label="看最近画面">
          <div class="hero-info">
            <h2>看最近 {replayMinutesLabel}</h2>
            {#if status.latest_replay}
              <p class="hero-meta">
                上次导出：{formatClockTime(status.latest_replay.created_at)}（{status.latest_replay.saved ? "已保留" : "临时"}）
              </p>
            {/if}
          </div>
          <div class="hero-actions">
            {#if status.latest_replay}
              <button disabled={busy} onclick={handleOpenLatestReplay}>打开上次</button>
            {/if}
            <button class="primary" disabled={busy} onclick={handleCaptureRecent}>
              立即回看 {replayMinutesLabel}
            </button>
          </div>
        </section>

        <div class="home-timeline-anchor">
          <TimelineView
            {timeline}
            {busy}
            recordingActive={status.recording_active === true}
            onPlaySegment={handlePlaySegment}
            onSplit={() => runAction(splitRecordFile, (res) => setFeedback(res.message))}
            onCleanup={handleCleanup}
            onDeleteSegment={handleDeleteSegment}
            onDeleteAllSegments={handleDeleteAllSegments}
            onOpenFolder={() => runAction(openSegmentsDir, (res) => setFeedback(res.message))}
          />
        </div>
      {:else if activePage === "saved"}
        <SavedReplaysPage
          {replays}
          {busy}
          onPlay={(entry) => (playerTarget = { kind: "replay", entry })}
          onKeep={handleKeepReplay}
          onDelete={handleDeleteReplay}
          onDeleteAll={handleDeleteAllReplays}
          onOpenFolder={() => runAction(openReplayDir, (res) => setFeedback(res.message))}
        />
      {:else}
        <SettingsPage
          {settings}
          obsConnected={status.obs_status === "connected"}
          {theme}
          {fontScale}
          {busy}
          onSave={handleSaveSettings}
          onReadObsDir={handleReadObsDir}
          onDetectObsPath={handleDetectObsPath}
          onLaunchObs={handleLaunchObs}
          onToggleTheme={handleToggleTheme}
          onChangeFontScale={handleChangeFontScale}
        />
      {/if}
    </div>
  </main>
</div>

{#if message}
  <div class="toast" class:is-error={isError} role="status" aria-live="polite">
    <span class="toast-dot" aria-hidden="true"></span>
    <span class="toast-text">{message}</span>
    {#if isError}
      <button class="toast-close" onclick={clearFeedback} aria-label="关闭提示">×</button>
    {/if}
  </div>
{/if}

{#if playerTarget}
  <ReplayPlayer
    target={playerTarget}
    {busy}
    onClose={() => (playerTarget = null)}
    onKeepReplay={handleKeepReplay}
    onDeleteReplay={handleDeleteReplay}
    onDeleteSegment={handleDeleteSegment}
    onSelectSegment={handlePlaySegment}
  />
{/if}
