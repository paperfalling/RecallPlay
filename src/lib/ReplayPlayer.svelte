<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import type { PlayerTarget, ReplayEntry, TimelineSegment } from "../types";

  interface Props {
    target: PlayerTarget;
    busy: boolean;
    onClose: () => void;
    onKeepReplay: (entry: ReplayEntry) => void;
    onDeleteReplay: (entry: ReplayEntry) => void;
    onDeleteSegment: (segment: TimelineSegment) => void;
    onSelectSegment: (segment: TimelineSegment) => void;
  }

  let {
    target,
    busy,
    onClose,
    onKeepReplay,
    onDeleteReplay,
    onDeleteSegment,
    onSelectSegment,
  }: Props = $props();

  let videoEl = $state<HTMLVideoElement | undefined>(undefined);
  let playing = $state(false);
  let currentTime = $state(0);
  let duration = $state(0);
  let speed = $state("1");
  let errorText = $state("");

  const activePath = $derived(target.kind === "replay" ? target.entry.path : target.segment.path);
  const title = $derived(target.kind === "replay" ? target.entry.name : target.segment.name);
  const subtitle = $derived.by(() => {
    if (target.kind === "replay") {
      return target.entry.saved ? "已保留回放" : "临时回放（内存轨导出）";
    }
    return target.segment.in_progress ? "时间轴分片（正在写入中）" : "时间轴分片（已封口）";
  });

  const mediaSrc = $derived.by(() => {
    try {
      return convertFileSrc(activePath);
    } catch {
      return "";
    }
  });

  const segmentIndex = $derived.by(() => {
    if (target.kind !== "segment") return -1;
    return target.segments.findIndex((item) => item.path === target.segment.path);
  });

  const hasPrev = $derived(target.kind === "segment" && segmentIndex > 0);
  const hasNext = $derived(
    target.kind === "segment" && segmentIndex >= 0 && segmentIndex < target.segments.length - 1
  );
  const canDelete = $derived(target.kind === "replay" || !target.segment.in_progress);

  $effect(() => {
    activePath;
    currentTime = 0;
    duration = 0;
    playing = false;
    errorText = "";
    speed = "1";
  });

  function formatTime(secs: number) {
    const safe = Number.isFinite(secs) ? Math.max(0, Math.floor(secs)) : 0;
    return `${String(Math.floor(safe / 60)).padStart(2, "0")}:${String(safe % 60).padStart(2, "0")}`;
  }

  function seekBy(delta: number) {
    if (!videoEl) return;
    const max = Number.isFinite(videoEl.duration) ? videoEl.duration : 0;
    videoEl.currentTime = Math.max(0, Math.min(max, videoEl.currentTime + delta));
  }

  function togglePlay() {
    if (!videoEl) return;
    if (videoEl.paused) {
      void videoEl.play().catch(() => {
        errorText = "无法播放该视频文件。";
      });
    } else {
      videoEl.pause();
    }
  }

  function applySpeed() {
    if (videoEl) {
      videoEl.playbackRate = Number(speed);
    }
  }

  function goSegment(offset: -1 | 1) {
    if (target.kind !== "segment") return;
    const next = target.segments[segmentIndex + offset];
    if (next) onSelectSegment(next);
  }

  function handleDelete() {
    if (target.kind === "replay") {
      onDeleteReplay(target.entry);
    } else {
      onDeleteSegment(target.segment);
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    const tag = (event.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (event.code === "Space") {
      event.preventDefault();
      togglePlay();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      seekBy(-5);
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      seekBy(5);
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="player-backdrop"
  role="presentation"
  onclick={(event) => {
    if (event.currentTarget === event.target) onClose();
  }}
>
  <div class="player-dialog" role="dialog" aria-modal="true" aria-label="回放播放器">
    <div class="player-header">
      <div>
        <span class="badge badge-accent">{subtitle}</span>
        <h2>{title}</h2>
      </div>
      <div class="player-header-actions">
        {#if target.kind === "replay" && !target.entry.saved}
          <button class="primary" disabled={busy} onclick={() => onKeepReplay(target.entry)}>
            保留此片段
          </button>
        {/if}
        <button
          class="danger danger-outline"
          disabled={busy || !canDelete}
          onclick={handleDelete}
          title={canDelete ? "删除当前视频" : "录制中不可删除"}
        >
          删除
        </button>
        <button class="icon-btn" onclick={onClose} aria-label="关闭播放器">×</button>
      </div>
    </div>

    <div class="video-shell">
      {#if mediaSrc}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video
          bind:this={videoEl}
          src={mediaSrc}
          autoplay
          controls
          onloadedmetadata={() => {
            applySpeed();
            duration = videoEl?.duration ?? 0;
          }}
          ontimeupdate={() => {
            currentTime = videoEl?.currentTime ?? 0;
          }}
          onplay={() => (playing = true)}
          onpause={() => (playing = false)}
          onended={() => {
            if (hasNext) goSegment(1);
          }}
          onerror={() => {
            errorText =
              target.kind === "segment" && target.segment.in_progress
                ? "当前分片仍在写入中，暂时无法完整播放（建议在 OBS 使用 混合 / Fragmented MP4，或等待该分片写完）。"
                : "无法播放此视频文件，请确认文件格式兼容（推荐 MP4）。";
          }}
        ></video>
      {/if}
      <div class="player-controls">
        <div class="player-controls-group">
          {#if target.kind === "segment"}
            <button onclick={() => goSegment(-1)} disabled={!hasPrev} aria-label="上一分片" title="上一分片">
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
                <rect x="5" y="5" width="2.4" height="14" rx="1" />
                <polygon points="19 5 9.5 12 19 19 19 5" />
              </svg>
            </button>
          {/if}
          <button onclick={() => seekBy(-10)} aria-label="后退 10 秒">-10s</button>
          <button class="play-pause-btn" onclick={togglePlay} aria-label={playing ? "暂停" : "播放"} title={playing ? "暂停（空格）" : "播放（空格）"}>
            {#if playing}
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
                <rect x="6" y="4.5" width="4.2" height="15" rx="1.2" />
                <rect x="13.8" y="4.5" width="4.2" height="15" rx="1.2" />
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
                <polygon points="7 4.5 20 12 7 19.5 7 4.5" />
              </svg>
            {/if}
          </button>
          <button onclick={() => seekBy(10)} aria-label="前进 10 秒">+10s</button>
          {#if target.kind === "segment"}
            <button onclick={() => goSegment(1)} disabled={!hasNext} aria-label="下一分片" title="下一分片">
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
                <polygon points="5 5 14.5 12 5 19 5 5" />
                <rect x="16.6" y="5" width="2.4" height="14" rx="1" />
              </svg>
            </button>
          {/if}
          <span>{formatTime(currentTime)} / {formatTime(duration)}</span>
        </div>

        <label class="player-controls-group">
          <span>倍速</span>
          <select bind:value={speed} onchange={applySpeed}>
            <option value="0.5">0.5x</option>
            <option value="1">1x</option>
            <option value="1.5">1.5x</option>
            <option value="2">2x</option>
          </select>
        </label>
      </div>
    </div>

    {#if errorText}
      <p class="player-error">{errorText}</p>
    {/if}
  </div>
</div>
