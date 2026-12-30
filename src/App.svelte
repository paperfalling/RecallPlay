<script lang="ts">
  import { onMount } from "svelte";
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { listen } from "@tauri-apps/api/event";
  import { connectObs, deleteSession, getAppStatus, listSessions, loadSettings, openRecordingsDirectory, saveReplay, saveSettings, toggleSession } from "./api";
  import type { AppSettings, AppStatus, SessionEntry } from "./types";

  let status: AppStatus = { obs_status: "disconnected", session_active: false, active_session_id: null, latest_clip: null, replay_seconds: 300, record_full: true, enable_replay_buffer: true, recording_active: null, replay_buffer_active: null };
  let settings: AppSettings = { obs_host: "127.0.0.1", obs_port: 4455, obs_password: "", recordings_dir: "", replay_seconds: 300, record_full: true, enable_replay_buffer: true };
  let sessions: SessionEntry[] = [];
  let message = "准备连接 OBS";
  let busy = false;
  let operation = "";
  let settingsOpen = false;
  let historyOpen = true;
  let sessionPanelOpen = true;
  let sessionPanelWidth = 280;
  let historyHeight = 220;
  let showAllSessions = false;
  let replayOpen = false;
  let replaySource = "";
  let replayName = "";
  let replayError = "";
  let replaySpeed = "1";
  let replayClips: string[] = [];
  let player: HTMLVideoElement | undefined;
  let playerTime = 0;
  let playerDuration = 0;
  let playerPlaying = false;
  let playerQueueOpen = false;
  let playerHistoryOpen = false;

  const text = {
    connected: "OBS 已连接", disconnected: "OBS 未连接", connect: "连接 OBS", start: "开始对局", end: "结束对局",
    saveSettings: "保存设置", chooseDirectory: "选择目录", openDirectory: "打开目录"
  };

  async function refresh() { status = await getAppStatus(); }
  async function refreshSessions() {
    try { sessions = await listSessions(); }
    catch (error) { message = localizeError(error instanceof Error ? error.message : String(error)); }
  }
  function localizeMessage(value: string) {
    if (value.startsWith("Connected to OBS")) return "OBS 已连接。";
    if (value.startsWith("Settings saved")) return "设置已保存。";
    if (value.startsWith("Session started")) return "对局已开始。";
    if (value.startsWith("Session ended")) return "对局已结束，回放片段已整理。";
    if (value.startsWith("Saved replay")) return "已保存回放片段。";
    if (value.startsWith("Opened the latest replay")) return "已打开最新回放。";
    if (value.startsWith("Opened recordings directory")) return "已打开回放保存目录。";
    if (value.startsWith("Session deleted")) return "记录已删除。";
    return value;
  }
  function localizeError(value: string) {
    if (value.startsWith("Cannot delete the active session")) return "无法删除：当前对局仍在进行中。";
    if (value.startsWith("Recording session not found")) return "删除记录失败：未找到该对局目录。";
    if (value.startsWith("Cannot resolve recordings directory")) return "删除记录失败：无法访问回放保存目录。";
    if (value.startsWith("Refusing to delete a path outside the recordings directory")) return "删除记录失败：该目录不在 RecallPlay 回放库内。";
    if (value.startsWith("Cannot delete session:")) return `删除记录失败：${value.slice("Cannot delete session:".length).trim()}`;
    return value;
  }
  async function run(action: () => Promise<{ message: string }>, pending = "") {
    busy = true; operation = pending;
    if (pending) message = pending;
    try { message = localizeMessage((await action()).message); return true; }
    catch (error) { message = localizeError(error instanceof Error ? error.message : String(error)); return false; }
    finally {
      try { await refresh(); }
      catch (error) { message = localizeError(error instanceof Error ? error.message : String(error)); }
      busy = false; operation = "";
    }
  }
  function connectionLabel() { return status.obs_status === "connected" ? text.connected : status.obs_status === "error" ? "OBS 连接失败，请重试" : text.disconnected; }
  function outputLabel(active: boolean | null, activeText: string) { return active === true ? activeText : active === false ? "未运行" : "状态未知"; }
  function clipLabel(path: string | null) { return path?.split(/[\\/]/).pop() ?? "暂无"; }
  function sessionTime(entry: SessionEntry) {
    if (!entry.started_at) return entry.id;
    const date = new Date(entry.started_at);
    return Number.isNaN(date.valueOf()) ? entry.id : date.toLocaleString();
  }
  function visibleSessions() { return showAllSessions ? sessions : sessions.slice(0, 2); }
  function activeSession() { return sessions.find((entry) => entry.id === status.active_session_id); }
  function clipCount(entry: SessionEntry) { return `${entry.clip_count} 个片段`; }
  function formatTime(seconds: number) {
    const safe = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
    return `${String(Math.floor(safe / 60)).padStart(2, "0")}:${String(safe % 60).padStart(2, "0")}`;
  }

  function showReplay(path = status.latest_clip, maximize = false) {
    if (!path) return;
    try {
      const owner = sessions.find((entry) => entry.clips.includes(path));
      replayClips = owner?.clips ?? [path];
      replaySpeed = "1"; replayName = clipLabel(path); replaySource = convertFileSrc(path); replayError = "";
      playerTime = 0; playerDuration = 0; playerPlaying = false; replayOpen = true;
      if (maximize) { playerQueueOpen = false; playerHistoryOpen = false; }
    } catch (error) { replayError = error instanceof Error ? error.message : String(error); replayOpen = true; }
  }
  function currentReplayIndex() { return replayClips.indexOf(status.latest_clip ?? "") >= 0 ? replayClips.indexOf(status.latest_clip ?? "") : replayClips.findIndex((clip) => clipLabel(clip) === replayName); }
  function selectReplay(path: string) { showReplay(path); }
  function adjacentReplay(direction: -1 | 1) {
    if (replayClips.length < 2) return;
    const current = Math.max(0, currentReplayIndex());
    selectReplay(replayClips[(current + direction + replayClips.length) % replayClips.length]);
  }
  function seekBy(seconds: number) { if (player) player.currentTime = Math.max(0, Math.min(player.duration || 0, player.currentTime + seconds)); }
  function togglePlayback() {
    if (!player) return;
    if (player.paused) void player.play().catch(() => { replayError = "无法开始播放此视频文件。"; });
    else player.pause();
  }
  function setReplaySpeed() { if (player) player.playbackRate = Number(replaySpeed); }
  function onPlayerMetadata() { setReplaySpeed(); playerDuration = player?.duration ?? 0; }
  function onPlayerTimeUpdate() { playerTime = player?.currentTime ?? 0; }
  function resizeSessionPanel(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const initialX = event.clientX;
    const initialWidth = sessionPanelWidth;
    const resize = (move: PointerEvent) => { sessionPanelWidth = Math.min(520, Math.max(220, initialWidth + initialX - move.clientX)); };
    const finish = () => { document.body.classList.remove("is-resizing-column"); window.removeEventListener("pointermove", resize); window.removeEventListener("pointerup", finish); };
    document.body.classList.add("is-resizing-column");
    window.addEventListener("pointermove", resize); window.addEventListener("pointerup", finish);
  }
  function resizeHistoryPanel(event: PointerEvent) {
    if (event.button !== 0 || !historyOpen) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const initialY = event.clientY;
    const initialHeight = historyHeight;
    const resize = (move: PointerEvent) => { historyHeight = Math.min(560, Math.max(110, initialHeight + initialY - move.clientY)); };
    const finish = () => { document.body.classList.remove("is-resizing-row"); window.removeEventListener("pointermove", resize); window.removeEventListener("pointerup", finish); };
    document.body.classList.add("is-resizing-row");
    window.addEventListener("pointermove", resize); window.addEventListener("pointerup", finish);
  }

  async function saveAndOpenReplay() {
    if (await run(saveReplay, "正在保存回放片段…")) { await refreshSessions(); if (status.latest_clip) showReplay(status.latest_clip, true); }
  }
  async function toggleCurrentSession() {
    await run(toggleSession, status.session_active ? "正在结束对局…" : "正在开始对局…");
    await refreshSessions();
  }
  async function saveCurrentSettings() {
    const saved = await run(async () => { const result = await saveSettings(settings); settings = result.settings; return result; }, "正在保存设置…");
    if (saved) settingsOpen = false;
  }
  async function chooseRecordingsDirectory() {
    try {
      const directory = await open({ directory: true, multiple: false, defaultPath: settings.recordings_dir });
      if (typeof directory === "string") { settings = { ...settings, recordings_dir: directory }; message = "已选择回放保存目录，请保存设置。"; }
    } catch (error) { message = localizeError(error instanceof Error ? error.message : String(error)); }
  }
  async function openRecordingsFolder() { await run(openRecordingsDirectory, "正在打开回放保存目录…"); }
  async function removeSession(entry: SessionEntry) {
    if (!window.confirm(`删除记录 ${entry.id}？\n其中的回放片段和 session.json 将被永久删除。`)) return;
    await run(() => deleteSession(entry.id)); await refreshSessions();
  }

  onMount(() => {
    const closeOnEscape = (event: KeyboardEvent) => { if (event.key === "Escape") { if (settingsOpen) settingsOpen = false; else replayOpen = false; } };
    window.addEventListener("keydown", closeOnEscape);
    let unlisten: (() => void) | undefined;
    listen("show-replay", async () => { await refresh(); await refreshSessions(); showReplay(status.latest_clip, true); }).then((dispose) => { unlisten = dispose; });
    const poll = window.setInterval(() => { void refresh(); }, 4000);
    return () => { window.clearInterval(poll); window.removeEventListener("keydown", closeOnEscape); unlisten?.(); };
  });

  loadSettings().then(async (loaded) => { settings = loaded; await Promise.all([refreshSessions(), refresh()]); }).catch((error) => { message = error instanceof Error ? error.message : String(error); });
</script>

<main class="app-shell" style={`--history-panel-height: ${historyOpen ? historyHeight : 76}px`}>
  <header class="app-header">
    <div class="brand"><strong>RecallPlay</strong><span>回看工作台</span></div>
    <div class="output-status" aria-label="OBS 实际输出状态">
      <span class:live={status.obs_status === "connected"} class:error={status.obs_status === "error"}><i></i>{connectionLabel()}</span>
      <span class:live={status.recording_active === true}><i></i>录制 {outputLabel(status.recording_active, "进行中")}</span>
      <span class:live={status.replay_buffer_active === true}><i></i>回放缓存 {outputLabel(status.replay_buffer_active, "运行中")}</span>
      <button class="icon-button" onclick={() => settingsOpen = true} aria-label="打开设置">⚙</button>
    </div>
  </header>

  <section class:session-collapsed={!sessionPanelOpen} class="workspace" style={`--session-panel-width: ${sessionPanelWidth}px`}>
    <div class="workspace-main">
      <div class="workspace-heading">
        <div><p class="eyebrow">{status.session_active ? `当前对局 · ${status.active_session_id}` : "准备开始新的对局"}</p><h1>{status.latest_clip ? "最近回放" : "开始捕捉精彩瞬间"}</h1></div>
        <div class="primary-actions">
          <button disabled={busy || !status.latest_clip} onclick={() => showReplay(status.latest_clip, true)}>回看最近回放</button>
          <button class="primary" disabled={busy || !status.enable_replay_buffer || !status.session_active} onclick={saveAndOpenReplay}>保存最近 {status.replay_seconds} 秒</button>
          <button disabled={busy} onclick={toggleCurrentSession}>{status.session_active ? text.end : text.start}</button>
        </div>
      </div>

      {#if status.latest_clip}
        <button class="latest-replay" onclick={() => showReplay(status.latest_clip, true)} disabled={busy} aria-label="播放最新回放">
          <span class="latest-mark">▶</span><span><strong>{clipLabel(status.latest_clip)}</strong><small>点击继续观看 · {status.replay_seconds} 秒回放</small></span><span class="latest-open">打开</span>
        </button>
      {:else}
        <div class="empty-workspace"><strong>{status.session_active ? "回放缓存已就绪" : "开始对局后即可保存即时回放"}</strong><span>{status.session_active ? "按 F8 保存最近一段画面。" : "RecallPlay 仅管理即时回放，不移动 OBS 的整局录像。"}</span></div>
      {/if}

      <div class="operation-line" aria-live="polite"><span>{operation || "等待操作"}</span><p>{message}</p></div>
    </div>

    {#if sessionPanelOpen}<div class="sidebar-resize-handle" role="separator" aria-orientation="vertical" aria-label="拖拽调整当前对局栏宽度" onpointerdown={resizeSessionPanel}></div>{/if}
    <aside class="session-summary" aria-label="当前对局">
      <div class="section-title"><h2>当前对局</h2><div class="section-title-tools"><span>{status.session_active ? "进行中" : "未开始"}</span><button class="icon-button" onclick={() => sessionPanelOpen = false} aria-label="收起当前对局" aria-expanded="true"><span class="chevron chevron-right"></span></button></div></div>
      {#if status.session_active}
        <strong class="session-id">{status.active_session_id}</strong>
        <div class="session-facts"><span>回放时长 {status.replay_seconds} 秒</span><span>{activeSession()?.clip_count ?? 0} 个已保存片段</span></div>
      {:else}<p>开始对局后，片段会归入独立的会话记录。</p>{/if}
      <button disabled={busy} onclick={() => run(connectObs, "正在连接 OBS…")}>{text.connect}</button>
    </aside>
    {#if !sessionPanelOpen}<button class="collapsed-side-toggle" onclick={() => sessionPanelOpen = true} aria-label="展开当前对局" aria-expanded="false"><span class="chevron chevron-left"></span><span>当前对局</span></button>{/if}
  </section>

  <section class:collapsed={!historyOpen} class="history-section" aria-label="已保存记录">
    {#if historyOpen}<div class="history-resize-handle" role="separator" aria-orientation="horizontal" aria-label="拖拽调整最近记录栏高度" onpointerdown={resizeHistoryPanel}></div>{/if}
    <div class="history-header"><div><p class="section-kicker">Library</p><h2>最近记录</h2></div><div class="history-tools"><button class="icon-button" onclick={() => historyOpen = !historyOpen} aria-label={historyOpen ? "收起最近记录" : "展开最近记录"} aria-expanded={historyOpen}><span class:chevron-down={historyOpen} class:chevron-up={!historyOpen} class="chevron"></span></button><button onclick={openRecordingsFolder} disabled={busy}>打开回放目录</button></div></div>
    {#if historyOpen}
      {#if sessions.length === 0}<p class="empty-sessions">暂无已保存的记录。</p>{:else}
        <div class="session-list">
          {#each visibleSessions() as entry}
            <article class="session-row"><div><strong>{entry.id}</strong><span>{sessionTime(entry)} · {clipCount(entry)}</span>{#if entry.clips.length > 0}<div class="clip-options">{#each entry.clips as clip}<button class="clip-choice" onclick={() => showReplay(clip)} title={clip}>{clipLabel(clip)}</button>{/each}</div>{/if}</div><button class="delete-session" disabled={busy || status.active_session_id === entry.id} onclick={() => removeSession(entry)} aria-label={`删除 ${entry.id}`} title="删除记录"><span class="trash-icon" aria-hidden="true"></span></button></article>
          {/each}
        </div>
        {#if sessions.length > 2}<button class="all-sessions" onclick={() => showAllSessions = !showAllSessions}>{showAllSessions ? "收起记录" : `全部记录（${sessions.length}）`} →</button>{/if}
      {/if}
    {/if}
  </section>

  {#if settingsOpen}
    <div class="drawer-backdrop" onclick={() => settingsOpen = false} role="presentation"></div>
    <aside class="settings-drawer" aria-label="设置">
      <div class="drawer-header"><div><p class="eyebrow">RecallPlay</p><h2>设置</h2></div><button class="icon-button" onclick={() => settingsOpen = false} aria-label="关闭设置">×</button></div>
      <div class="setting-group"><h3>OBS 连接</h3><label><span>OBS 地址</span><input bind:value={settings.obs_host} disabled={busy || status.session_active} /></label><label><span>OBS 端口</span><input type="number" bind:value={settings.obs_port} min="1" max="65535" disabled={busy || status.session_active} /></label><label><span>OBS 密码</span><input type="password" bind:value={settings.obs_password} autocomplete="off" disabled={busy || status.session_active} /></label></div>
      <div class="setting-group"><h3>回放库</h3><label><span>保存目录</span><input bind:value={settings.recordings_dir} disabled={busy || status.session_active} /></label><div class="drawer-actions"><button disabled={busy || status.session_active} onclick={chooseRecordingsDirectory}>{text.chooseDirectory}</button><button disabled={busy || status.session_active} onclick={openRecordingsFolder}>{text.openDirectory}</button></div><label><span>回放缓存秒数</span><input type="number" bind:value={settings.replay_seconds} min="30" step="30" disabled={busy || status.session_active || !settings.enable_replay_buffer} /></label></div>
      <div class="setting-group"><h3>输出选项</h3><label class="switch"><input type="checkbox" bind:checked={settings.record_full} disabled={busy || status.session_active} /><span>整局录制</span></label><label class="switch"><input type="checkbox" bind:checked={settings.enable_replay_buffer} disabled={busy || status.session_active} /><span>即时回放</span></label></div>
      <button class="primary save-settings" disabled={busy || status.session_active} onclick={saveCurrentSettings}>{text.saveSettings}</button>
    </aside>
  {/if}

  {#if replayOpen}
    <section class="replay-overlay" aria-label="回放播放器" role="presentation" onclick={(event) => { if (event.currentTarget === event.target) replayOpen = false; }}>
      <div class:queue-open={playerQueueOpen} class:history-open={playerHistoryOpen} class="replay-workspace" role="dialog" aria-modal="true" aria-label="回放播放器">
        <header class="replay-header"><div><p class="eyebrow">{status.active_session_id ? `当前对局 · ${status.active_session_id}` : "历史回放"}</p><h2>{replayName}</h2></div><div class="replay-header-actions"><button class:active={playerQueueOpen} onclick={() => playerQueueOpen = !playerQueueOpen} aria-pressed={playerQueueOpen}>片段栏</button><button class:active={playerHistoryOpen} onclick={() => playerHistoryOpen = !playerHistoryOpen} aria-pressed={playerHistoryOpen}>历史</button><button class="icon-button" onclick={() => replayOpen = false} aria-label="关闭回放">×</button></div></header>
        <div class="replay-body"><div class="video-column">{#if replaySource}<div class="video-frame"><!-- svelte-ignore a11y_media_has_caption --><video bind:this={player} src={replaySource} autoplay controls onloadedmetadata={onPlayerMetadata} ontimeupdate={onPlayerTimeUpdate} onplay={() => playerPlaying = true} onpause={() => playerPlaying = false} onended={() => adjacentReplay(1)} onerror={() => replayError = "无法播放此视频文件。"}></video><div class="player-controls"><div><button onclick={() => adjacentReplay(-1)} disabled={replayClips.length < 2} aria-label="上一段">‹‹</button><button onclick={() => seekBy(-10)} aria-label="后退十秒">-10</button><button onclick={togglePlayback} aria-label={playerPlaying ? "暂停" : "播放"}>{playerPlaying ? "Ⅱ" : "▶"}</button><button onclick={() => seekBy(10)} aria-label="前进十秒">+10</button><button onclick={() => adjacentReplay(1)} disabled={replayClips.length < 2} aria-label="下一段">››</button><span>{formatTime(playerTime)} / {formatTime(playerDuration)}</span></div><label><span>倍速</span><select bind:value={replaySpeed} onchange={setReplaySpeed}><option value="0.5">0.5x</option><option value="1">1x</option><option value="1.5">1.5x</option><option value="2">2x</option></select></label></div></div>{/if}{#if replayError}<p class="replay-error">{replayError}</p>{/if}</div>
          <aside class="replay-queue"><div class="section-title"><h3>当前片段</h3><span>{replayClips.length} 段</span></div>{#each replayClips as clip}<button class:chosen={clipLabel(clip) === replayName} class="queue-clip" onclick={() => selectReplay(clip)}><span>▶</span><strong>{clipLabel(clip)}</strong></button>{/each}</aside></div>
        <section class="replay-history"><div class="section-title"><h3>最近记录</h3><button onclick={() => playerHistoryOpen = false}>收起</button></div>{#each sessions.slice(0, 2) as entry}<button class="replay-session" onclick={() => { if (entry.clips[0]) showReplay(entry.clips[0]); }}><strong>{entry.id}</strong><span>{clipCount(entry)}</span></button>{/each}</section>
      </div>
    </section>
  {/if}
</main>
