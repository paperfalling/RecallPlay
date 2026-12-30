<script lang="ts">
  import type { TimelineSegment, TimelineSnapshot } from "../types";

  interface Props {
    timeline: TimelineSnapshot | null;
    busy: boolean;
    recordingActive: boolean;
    onPlaySegment: (segment: TimelineSegment) => void;
    onSplit: () => void;
    onCleanup: () => void;
    onDeleteSegment: (segment: TimelineSegment) => void;
    onDeleteAllSegments: () => void;
    onOpenFolder: () => void;
  }

  let {
    timeline,
    busy,
    recordingActive,
    onPlaySegment,
    onSplit,
    onCleanup,
    onDeleteSegment,
    onDeleteAllSegments,
    onOpenFolder,
  }: Props = $props();

  let menuSegment = $state<TimelineSegment | null>(null);
  let menuX = $state(0);
  let menuY = $state(0);

  function openContextMenu(event: MouseEvent, segment: TimelineSegment) {
    event.preventDefault();
    menuSegment = segment;
    menuX = Math.min(event.clientX, window.innerWidth - 160);
    menuY = Math.min(event.clientY, window.innerHeight - 100);
  }

  function handleWheelScroll(event: WheelEvent) {
    const el = event.currentTarget as HTMLElement;
    if (el.scrollWidth <= el.clientWidth) return;
    if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
      event.preventDefault();
      el.scrollLeft += event.deltaY;
    }
  }

  function closeMenu() {
    menuSegment = null;
  }

  function formatBytes(bytes: number) {
    if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`;
    if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${bytes} B`;
  }

  function formatDuration(secs: number) {
    const mins = Math.floor(secs / 60);
    if (mins >= 60) {
      return `${Math.floor(mins / 60)}h ${mins % 60}m`;
    }
    return `${mins} 分钟`;
  }

  function formatShortTime(iso: string) {
    const date = new Date(iso);
    if (Number.isNaN(date.valueOf())) return iso;
    return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  }

  const limitSummary = $derived.by(() => {
    if (!timeline) return "";
    const parts: string[] = [];
    if (timeline.retention_max_segments > 0) parts.push(`${timeline.retention_max_segments} 片`);
    if (timeline.retention_minutes > 0) parts.push(`${timeline.retention_minutes} 分钟`);
    if (timeline.retention_max_gb > 0) parts.push(`${timeline.retention_max_gb} GB`);
    return parts.length > 0 ? `上限 ${parts.join(" / ")}` : "不限制";
  });
</script>

<svelte:window
  onclick={closeMenu}
  onkeydown={(event) => {
    if (event.key === "Escape") closeMenu();
  }}
/>

<section class="card timeline-card" aria-label="时间轴">
  <div class="timeline-head">
    <h2>时间轴</h2>
    <div class="timeline-tools">
      <button onclick={onSplit} disabled={busy || !recordingActive}>分割分片</button>
      <button onclick={onCleanup} disabled={busy || timeline?.locked}>清理</button>
      <button onclick={onOpenFolder} disabled={busy}>打开目录</button>
      <button
        class="danger danger-outline"
        onclick={onDeleteAllSegments}
        disabled={busy || timeline?.locked || !timeline?.segments.length}
      >
        清空分片
      </button>
    </div>
  </div>

  {#if timeline}
    <div class="timeline-summary">
      <span>
        {formatDuration(timeline.total_duration_estimate_secs)} · {timeline.segment_count} 片 · {formatBytes(timeline.total_bytes)} · {limitSummary}
      </span>
      <span class={timeline.locked ? "badge badge-warn" : "badge badge-muted"}>
        {timeline.locked ? "已锁定" : "自动清理"}
      </span>
    </div>

    {#if timeline.segments.length === 0}
      <div class="empty-state">
        <strong>暂无分片</strong>
        <span>在 OBS 开启分片录制并配置分片目录后会自动显示。</span>
      </div>
    {:else}
      <div class="segment-strip" onwheel={handleWheelScroll}>
        {#each timeline.segments as segment (segment.id)}
          <button
            class="segment-pill"
            class:in-progress={segment.in_progress}
            onclick={() => onPlaySegment(segment)}
            oncontextmenu={(event) => openContextMenu(event, segment)}
            title={`${segment.name} · ${formatBytes(segment.size_bytes)}（右键可删除）`}
          >
            <span>{segment.in_progress ? "录制中" : formatShortTime(segment.timestamp)}</span>
            <small>{formatBytes(segment.size_bytes)}</small>
          </button>
        {/each}
      </div>
    {/if}
  {:else}
    <div class="empty-state">
      <span>加载中…</span>
    </div>
  {/if}
</section>

{#if menuSegment}
  <div
    class="context-menu"
    style={`left: ${menuX}px; top: ${menuY}px`}
    role="menu"
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
    onkeydown={(event) => {
      if (event.key === "Escape") closeMenu();
    }}
  >
    <button
      role="menuitem"
      onclick={() => {
        if (menuSegment) onPlaySegment(menuSegment);
        closeMenu();
      }}
    >
      播放此分片
    </button>
    <button
      role="menuitem"
      class="danger"
      disabled={busy || menuSegment.in_progress}
      onclick={() => {
        if (menuSegment) onDeleteSegment(menuSegment);
        closeMenu();
      }}
    >
      {menuSegment.in_progress ? "录制中不可删除" : "删除此分片"}
    </button>
  </div>
{/if}
