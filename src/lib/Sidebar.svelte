<script lang="ts">
  import { getThemeOption, THEME_OPTIONS, type AppStatus, type PageId, type ThemeMode } from "../types";

  interface Props {
    activePage: PageId;
    collapsed: boolean;
    theme: ThemeMode;
    status: AppStatus;
    busy: boolean;
    onNavigate: (page: PageId) => void;
    onToggleCollapse: () => void;
    onChangeTheme: (theme: ThemeMode) => void;
    onToggleLock: () => void;
  }

  let {
    activePage,
    collapsed,
    theme,
    status,
    busy,
    onNavigate,
    onToggleCollapse,
    onChangeTheme,
    onToggleLock,
  }: Props = $props();

  const currentTheme = $derived(getThemeOption(theme));

  function cycleTheme() {
    const idx = THEME_OPTIONS.findIndex((item) => item.id === theme);
    const next = THEME_OPTIONS[(idx + 1) % THEME_OPTIONS.length];
    onChangeTheme(next.id);
  }

  const obsLabel = $derived(
    status.obs_status === "connected"
      ? "OBS 已连接"
      : status.obs_status === "error"
        ? "OBS 异常"
        : "OBS 未连接"
  );
  const replayLabel = $derived(
    status.obs_status !== "connected"
      ? "回放缓存未连接"
      : status.replay_buffer_active === true
        ? `回放缓存 ${Math.round(status.replay_seconds / 60)}m`
        : status.replay_buffer_active === false
          ? "回放缓存未开"
          : "回放缓存不可用"
  );
  const timelineLabel = $derived(
    status.obs_status !== "connected"
      ? "分片录制未连接"
      : status.recording_active === true
        ? "分片录制中"
        : status.recording_active === false
          ? "分片未录制"
          : "分片状态不可用"
  );
</script>

<aside class="sidebar" aria-label="侧边导航">
  <div class="sidebar-top">
    <div class="sidebar-brand">
      {#if !collapsed}
        <span class="sidebar-brand-title">RecallPlay</span>
      {/if}
      <button
        class="collapse-btn"
        onclick={onToggleCollapse}
        aria-label={collapsed ? "展开侧边栏" : "收起侧边栏"}
        title={collapsed ? "展开侧边栏" : "收起侧边栏"}
      >
        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <line x1="9" y1="4" x2="9" y2="20" />
          {#if collapsed}
            <polyline points="13 9 16 12 13 15" />
          {:else}
            <polyline points="15 9 12 12 15 15" />
          {/if}
        </svg>
      </button>
    </div>

    <nav class="nav-list">
      <button
        class="nav-item"
        class:active={activePage === "home"}
        onclick={() => onNavigate("home")}
        title="回看工作台"
      >
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="9" />
          <polygon points="10 8.5 16 12 10 15.5 10 8.5" />
        </svg>
        {#if !collapsed}<span>回看工作台</span>{/if}
      </button>

      <button
        class="nav-item"
        class:active={activePage === "saved"}
        onclick={() => onNavigate("saved")}
        title="已保留回放"
      >
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z" />
        </svg>
        {#if !collapsed}<span>已保留回放</span>{/if}
      </button>

      <button
        class="nav-item"
        class:active={activePage === "settings"}
        onclick={() => onNavigate("settings")}
        title="设置与 OBS"
      >
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="3" />
          <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09c-.66 0-1.25.4-1.51 1z" />
        </svg>
        {#if !collapsed}<span>设置与 OBS</span>{/if}
      </button>
    </nav>
  </div>

  <div class="sidebar-bottom">
    {#if !collapsed}
      <div class="status-block" aria-label="运行状态">
        <div class="status-row">
          <span
            class="status-dot"
            class:live={status.obs_status === "connected"}
            class:error={status.obs_status === "error"}
          ></span>
          <span>{obsLabel}</span>
        </div>
        <div class="status-row">
          <span class="status-dot" class:live={status.replay_buffer_active === true}></span>
          <span>{replayLabel}</span>
        </div>
        <div class="status-row">
          <span class="status-dot" class:live={status.recording_active === true}></span>
          <span>{timelineLabel}</span>
        </div>
      </div>
    {/if}

    <button
      class="sidebar-action"
      class:locked={status.retention_locked}
      disabled={busy}
      onclick={onToggleLock}
      title={status.retention_locked ? "已锁定保留（暂停自动清理）" : "锁定保留"}
    >
      <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="4" y="11" width="16" height="10" rx="2" />
        {#if status.retention_locked}
          <path d="M8 11V7a4 4 0 0 1 8 0v4" />
        {:else}
          <path d="M8 11V7a4 4 0 0 1 7.6-1.7" />
        {/if}
      </svg>
      {#if !collapsed}
        <span>{status.retention_locked ? "已锁定保留" : "锁定保留"}</span>
      {/if}
    </button>

    <button
      class="sidebar-action"
      onclick={cycleTheme}
      title={`当前主题：${currentTheme.label}（点击切换下一个）`}
    >
      {#if currentTheme.isDark}
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />
        </svg>
      {:else}
        <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <circle cx="12" cy="12" r="4" />
          <line x1="12" y1="2" x2="12" y2="5" />
          <line x1="12" y1="19" x2="12" y2="22" />
          <line x1="4.9" y1="4.9" x2="7.1" y2="7.1" />
          <line x1="16.9" y1="16.9" x2="19.1" y2="19.1" />
          <line x1="2" y1="12" x2="5" y2="12" />
          <line x1="19" y1="12" x2="22" y2="12" />
          <line x1="4.9" y1="19.1" x2="7.1" y2="16.9" />
          <line x1="16.9" y1="7.1" x2="19.1" y2="4.9" />
        </svg>
      {/if}
      {#if !collapsed}
        <span>主题：{currentTheme.label}</span>
      {/if}
    </button>
  </div>
</aside>
