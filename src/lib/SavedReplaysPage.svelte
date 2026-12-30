<script lang="ts">
  import type { ReplayEntry } from "../types";

  interface Props {
    replays: ReplayEntry[];
    busy: boolean;
    onPlay: (entry: ReplayEntry) => void;
    onKeep: (entry: ReplayEntry) => void;
    onDelete: (entry: ReplayEntry) => void;
    onDeleteAll: (scope: "temp" | "saved" | "all") => void;
    onOpenFolder: () => void;
  }

  let { replays, busy, onPlay, onKeep, onDelete, onDeleteAll, onOpenFolder }: Props = $props();

  const savedReplays = $derived(replays.filter((item) => item.saved));
  const tempReplays = $derived(replays.filter((item) => !item.saved));

  function formatBytes(bytes: number) {
    if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
    return `${bytes} B`;
  }

  function formatTime(iso: string) {
    const date = new Date(iso);
    return Number.isNaN(date.valueOf()) ? iso : date.toLocaleString();
  }
</script>

<div class="page-header">
  <h1>已保留回放</h1>
  <div class="control-row">
    <button
      class="danger danger-outline"
      onclick={() => onDeleteAll("all")}
      disabled={busy || replays.length === 0}
    >
      删除所有回放
    </button>
    <button onclick={onOpenFolder} disabled={busy}>打开目录</button>
  </div>
</div>

<section class="replay-section">
  <div class="section-heading">
    <h2>已保留（{savedReplays.length}）</h2>
  </div>
  {#if savedReplays.length === 0}
    <div class="card empty-state">
      <strong>暂无已保留回放</strong>
    </div>
  {:else}
    <div class="replay-list">
      {#each savedReplays as entry (entry.id)}
        <article class="replay-row">
          <div class="replay-row-info">
            <strong>{entry.name}</strong>
            <span>{formatTime(entry.created_at)} · {formatBytes(entry.size_bytes)}</span>
          </div>
          <div class="replay-row-actions">
            <button onclick={() => onPlay(entry)}>播放</button>
            <button class="danger" disabled={busy} onclick={() => onDelete(entry)}>删除</button>
          </div>
        </article>
      {/each}
    </div>
  {/if}
</section>

<section class="replay-section">
  <div class="section-heading">
    <h2>临时回放（{tempReplays.length}）</h2>
    <button
      class="danger danger-outline"
      onclick={() => onDeleteAll("temp")}
      disabled={busy || tempReplays.length === 0}
    >
      清空临时
    </button>
  </div>
  {#if tempReplays.length === 0}
    <div class="card empty-state">
      <strong>暂无临时回放</strong>
    </div>
  {:else}
    <div class="replay-list">
      {#each tempReplays as entry (entry.id)}
        <article class="replay-row">
          <div class="replay-row-info">
            <strong>{entry.name}</strong>
            <span>{formatTime(entry.created_at)} · {formatBytes(entry.size_bytes)}</span>
          </div>
          <div class="replay-row-actions">
            <button onclick={() => onPlay(entry)}>播放</button>
            <button class="primary" disabled={busy} onclick={() => onKeep(entry)}>保留</button>
            <button class="danger" disabled={busy} onclick={() => onDelete(entry)}>删除</button>
          </div>
        </article>
      {/each}
    </div>
  {/if}
</section>
