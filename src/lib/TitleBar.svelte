<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";

  const appWindow = getCurrentWindow();
  let maximized = $state(false);

  async function syncMaximized() {
    try {
      maximized = await appWindow.isMaximized();
    } catch {
      // ignore
    }
  }

  onMount(() => {
    void syncMaximized();
    let unlisten: (() => void) | undefined;
    void appWindow
      .onResized(() => {
        void syncMaximized();
      })
      .then((dispose) => {
        unlisten = dispose;
      });
    return () => {
      unlisten?.();
    };
  });

  function handleMinimize() {
    void appWindow.minimize();
  }

  function handleToggleMaximize() {
    void appWindow.toggleMaximize();
  }

  function handleClose() {
    void appWindow.close();
  }
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="titlebar-brand" data-tauri-drag-region>
    <span class="titlebar-dot" aria-hidden="true" data-tauri-drag-region></span>
    <span class="titlebar-title" data-tauri-drag-region>RecallPlay</span>
  </div>

  <div class="titlebar-controls">
    <button
      class="titlebar-btn"
      onclick={handleMinimize}
      aria-label="最小化"
      title="最小化"
    >
      <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.2" aria-hidden="true">
        <line x1="1.5" y1="6" x2="10.5" y2="6" />
      </svg>
    </button>
    <button
      class="titlebar-btn"
      onclick={handleToggleMaximize}
      aria-label={maximized ? "还原" : "最大化"}
      title={maximized ? "还原" : "最大化"}
    >
      {#if maximized}
        <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.1" aria-hidden="true">
          <rect x="1.8" y="3.5" width="6.7" height="6.7" rx="0.8" />
          <path d="M3.8 3.5V2.2a.7.7 0 0 1 .7-.7h5.3a.7.7 0 0 1 .7.7v5.3a.7.7 0 0 1-.7.7H8.5" />
        </svg>
      {:else}
        <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.1" aria-hidden="true">
          <rect x="1.8" y="1.8" width="8.4" height="8.4" rx="0.8" />
        </svg>
      {/if}
    </button>
    <button
      class="titlebar-btn is-close"
      onclick={handleClose}
      aria-label="关闭"
      title="关闭"
    >
      <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" aria-hidden="true">
        <line x1="2.2" y1="2.2" x2="9.8" y2="9.8" />
        <line x1="9.8" y1="2.2" x2="2.2" y2="9.8" />
      </svg>
    </button>
  </div>
</header>
