<script lang="ts">
  import { onDestroy } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { setShortcutsSuspended } from "../api";
  import {
    createDefaultSettings,
    THEME_OPTIONS,
    type AppSettings,
    type FontScale,
    type ThemeMode,
  } from "../types";

  interface Props {
    settings: AppSettings;
    obsConnected: boolean;
    launchingObs: boolean;
    theme: ThemeMode;
    fontScale: FontScale;
    busy: boolean;
    onSave: (next: AppSettings, options?: { silentSuccess?: boolean }) => Promise<boolean>;
    onReadObsDir: () => Promise<string | null>;
    onDetectObsPath: () => Promise<string | null>;
    onLaunchObs: () => void;
    onChangeTheme: (theme: ThemeMode) => void;
    onChangeFontScale: (scale: FontScale) => void;
  }

  let {
    settings,
    obsConnected,
    launchingObs,
    theme,
    fontScale,
    busy,
    onSave,
    onReadObsDir,
    onDetectObsPath,
    onLaunchObs,
    onChangeTheme,
    onChangeFontScale,
  }: Props = $props();

  let draft = $state<AppSettings>(createDefaultSettings());

  let saveState = $state<"idle" | "saving" | "saved" | "error">("idle");
  let recordingShortcut = $state<"shortcut_capture_recent" | "shortcut_open_latest" | null>(null);
  let lastSavedJson = "";
  let saveTimer: number | undefined;
  let shortcutsSuspended = false;

  function beginShortcutCapture(field: "shortcut_capture_recent" | "shortcut_open_latest") {
    recordingShortcut = field;
    if (!shortcutsSuspended) {
      shortcutsSuspended = true;
      void setShortcutsSuspended(true).catch(() => {});
    }
  }

  function endShortcutCapture(field?: "shortcut_capture_recent" | "shortcut_open_latest") {
    if (!field || recordingShortcut === field) {
      recordingShortcut = null;
    }
    if (shortcutsSuspended) {
      shortcutsSuspended = false;
      void setShortcutsSuspended(false).catch(() => {});
    }
  }

  onDestroy(() => {
    if (saveTimer !== undefined) {
      window.clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    if (shortcutsSuspended) {
      shortcutsSuspended = false;
      void setShortcutsSuspended(false).catch(() => {});
    }
  });

  function formatShortcutFromEvent(event: KeyboardEvent): string | null {
    if (["Control", "Shift", "Alt", "Meta"].includes(event.key)) return null;
    const parts: string[] = [];
    if (event.ctrlKey) parts.push("Ctrl");
    if (event.altKey) parts.push("Alt");
    if (event.shiftKey) parts.push("Shift");
    const key =
      event.key.length === 1
        ? event.key.toUpperCase()
        : /^F\d{1,2}$/i.test(event.key)
          ? event.key.toUpperCase()
          : event.key;
    parts.push(key);
    return parts.join("+");
  }

  function handleShortcutKeydown(
    event: KeyboardEvent,
    field: "shortcut_capture_recent" | "shortcut_open_latest"
  ) {
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      endShortcutCapture(field);
      return;
    }
    if (event.key === "Backspace" || event.key === "Delete") {
      draft = { ...draft, [field]: "" };
      endShortcutCapture(field);
      scheduleSave(true);
      return;
    }
    const combo = formatShortcutFromEvent(event);
    if (!combo) return;
    draft = { ...draft, [field]: combo };
    endShortcutCapture(field);
    scheduleSave(true);
  }

  function clearShortcut(field: "shortcut_capture_recent" | "shortcut_open_latest") {
    draft = { ...draft, [field]: "" };
    if (recordingShortcut === field) endShortcutCapture(field);
    scheduleSave(true);
  }

  $effect(() => {
    const incoming = JSON.stringify(settings);
    if (incoming !== lastSavedJson) {
      draft = { ...settings };
      lastSavedJson = incoming;
    }
  });

  function scheduleSave(immediate = false) {
    if (saveTimer !== undefined) {
      window.clearTimeout(saveTimer);
      saveTimer = undefined;
    }
    const snapshot = { ...draft };
    const serialized = JSON.stringify(snapshot);
    if (serialized === lastSavedJson) return;

    saveState = "saving";
    const commit = async () => {
      const ok = await onSave(snapshot, { silentSuccess: true });
      if (ok) {
        lastSavedJson = JSON.stringify(snapshot);
        saveState = "saved";
      } else {
        saveState = "error";
      }
    };

    if (immediate) {
      void commit();
    } else {
      saveTimer = window.setTimeout(() => {
        saveTimer = undefined;
        void commit();
      }, 450);
    }
  }

  function handleRetentionKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      (event.currentTarget as HTMLInputElement).blur();
    }
  }

  async function pickDir(field: "replay_dir" | "segments_dir") {
    const selected = await open({
      directory: true,
      multiple: false,
      defaultPath: draft[field],
    });
    if (typeof selected === "string") {
      draft = { ...draft, [field]: selected };
      scheduleSave(true);
    }
  }

  async function fillFromObs() {
    const dir = await onReadObsDir();
    if (dir) {
      draft = { ...draft, segments_dir: dir };
      scheduleSave(true);
    }
  }

  async function pickObsExe() {
    const selected = await open({
      directory: false,
      multiple: false,
      filters: [{ name: "OBS 可执行文件", extensions: ["exe"] }],
      defaultPath: draft.obs_exe_path || undefined,
    });
    if (typeof selected === "string") {
      draft = { ...draft, obs_exe_path: selected };
      scheduleSave(true);
    }
  }

  async function autoFindObs() {
    const found = await onDetectObsPath();
    if (found) {
      draft = { ...draft, obs_exe_path: found };
      scheduleSave(true);
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>设置与 OBS</h1>
  </div>
  <span class="save-indicator">
    {#if saveState === "saving"}
      正在保存…
    {:else if saveState === "saved"}
      已自动保存
    {:else if saveState === "error"}
      保存失败
    {:else}
      修改自动保存
    {/if}
  </span>
</div>

<div class="settings-grid">
  <section class="card settings-card">
    <h2>OBS 连接</h2>
    <div class="field-row">
      <div class="field">
        <label for="obs-host">OBS 地址</label>
        <input
          id="obs-host"
          bind:value={draft.obs_host}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
      <div class="field">
        <label for="obs-port">WebSocket 端口</label>
        <input
          id="obs-port"
          type="number"
          min="1"
          max="65535"
          bind:value={draft.obs_port}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
    </div>
    <div class="field">
      <label for="obs-pass">WebSocket 密码</label>
      <input
        id="obs-pass"
        type="password"
        autocomplete="off"
        bind:value={draft.obs_password}
        oninput={() => scheduleSave()}
        onblur={() => scheduleSave(true)}
      />
    </div>
    <p class="hint-text">
      OBS 录制格式建议使用 <strong>混合 / Fragmented MP4 (.mp4)</strong>。
    </p>
  </section>

  <section class="card settings-card">
    <h2>内存回放</h2>
    <div class="field">
      <label for="replay-dir">保存目录</label>
      <div class="input-with-btn">
        <input
          id="replay-dir"
          bind:value={draft.replay_dir}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
        <button disabled={busy} onclick={() => pickDir("replay_dir")}>选择</button>
      </div>
    </div>
    <div class="field-row">
      <div class="field">
        <label for="replay-sec">回放时长（秒）</label>
        <input
          id="replay-sec"
          type="number"
          min="15"
          step="15"
          bind:value={draft.replay_seconds}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
      <div class="field">
        <label for="max-temp">临时文件上限（0=不限）</label>
        <input
          id="max-temp"
          type="number"
          min="0"
          bind:value={draft.max_temp_replays}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
    </div>
  </section>

  <section class="card settings-card full">
    <h2>自动启动 OBS</h2>
    <div class="field">
      <label for="obs-exe">OBS 程序路径（obs64.exe，留空时自动查找）</label>
      <div class="input-with-btn">
        <input
          id="obs-exe"
          bind:value={draft.obs_exe_path}
          placeholder="例如 C:\Program Files\obs-studio\bin\64bit\obs64.exe"
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
        <button disabled={busy} onclick={autoFindObs}>自动查找</button>
        <button disabled={busy} onclick={pickObsExe}>选择</button>
        <button class="primary" disabled={busy || obsConnected || launchingObs} onclick={onLaunchObs}>
          {obsConnected ? "OBS 已运行" : launchingObs ? "正在启动…" : "立即启动 OBS"}
        </button>
      </div>
    </div>
    <div class="switch-grid">
      <label class="switch-item">
        <input
          type="checkbox"
          bind:checked={draft.auto_launch_obs}
          onchange={() => scheduleSave(true)}
        />
        <span>打开 RecallPlay 时自动启动 OBS</span>
      </label>
      <label class="switch-item">
        <input
          type="checkbox"
          bind:checked={draft.minimize_obs_to_tray}
          onchange={() => scheduleSave(true)}
        />
        <span>启动时最小化到系统托盘</span>
      </label>
      <label class="switch-item">
        <input
          type="checkbox"
          bind:checked={draft.auto_start_replay_buffer}
          onchange={() => scheduleSave(true)}
        />
        <span>启动时自动开启回放缓存</span>
      </label>
      <label class="switch-item">
        <input
          type="checkbox"
          bind:checked={draft.auto_start_recording}
          onchange={() => scheduleSave(true)}
        />
        <span>启动时自动开启分片录制</span>
      </label>
    </div>
  </section>

  <section class="card settings-card full">
    <h2>分片时间轴</h2>
    <div class="field-row">
      <div class="field">
        <label for="seg-dir">分片目录</label>
        <div class="input-with-btn">
          <input
            id="seg-dir"
            bind:value={draft.segments_dir}
            oninput={() => scheduleSave()}
            onblur={() => scheduleSave(true)}
          />
          <button disabled={busy} onclick={fillFromObs}>从 OBS 读取</button>
          <button disabled={busy} onclick={() => pickDir("segments_dir")}>选择</button>
        </div>
      </div>
      <div class="field">
        <label for="seg-sec">OBS 分片时长（秒，用于估算总时长）</label>
        <input
          id="seg-sec"
          type="number"
          min="10"
          step="30"
          bind:value={draft.segment_seconds}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
    </div>
    <div class="field-row-3">
      <div class="field">
        <label for="max-seg">分片数量上限（0=不限）</label>
        <input
          id="max-seg"
          type="number"
          min="0"
          bind:value={draft.retention_max_segments}
          onkeydown={handleRetentionKeydown}
          onblur={() => scheduleSave(true)}
        />
      </div>
      <div class="field">
        <label for="ret-min">保留时长上限（分钟，0=不限）</label>
        <input
          id="ret-min"
          type="number"
          min="0"
          bind:value={draft.retention_minutes}
          onkeydown={handleRetentionKeydown}
          onblur={() => scheduleSave(true)}
        />
      </div>
      <div class="field">
        <label for="ret-gb">保留容量上限（GB，0=不限）</label>
        <input
          id="ret-gb"
          type="number"
          min="0"
          step="0.5"
          bind:value={draft.retention_max_gb}
          onkeydown={handleRetentionKeydown}
          onblur={() => scheduleSave(true)}
        />
      </div>
    </div>
    <p class="hint-text">保留上限在输入框失焦或按回车后保存，避免输入途中误删旧分片。</p>
  </section>

  <section class="card settings-card full">
    <h2>外观与刷新</h2>
    <div class="field">
      <span class="field-label">主题配色</span>
      <div class="theme-picker" role="radiogroup" aria-label="选择主题配色">
        {#each THEME_OPTIONS as item (item.id)}
          <button
            class="theme-chip"
            class:active={theme === item.id}
            role="radio"
            aria-checked={theme === item.id}
            onclick={() => onChangeTheme(item.id)}
          >
            <span
              class="theme-swatch"
              style={`background: ${item.swatchBg}; --swatch-accent: ${item.swatchAccent};`}
              aria-hidden="true"
            ></span>
            <span>{item.label}</span>
          </button>
        {/each}
      </div>
    </div>
    <div class="field-row">
      <div class="field">
        <label for="font-scale-select">界面字号</label>
        <select
          id="font-scale-select"
          value={fontScale}
          onchange={(e) => onChangeFontScale((e.currentTarget as HTMLSelectElement).value as FontScale)}
        >
          <option value="sm">小</option>
          <option value="md">标准</option>
          <option value="lg">大</option>
          <option value="xl">超大</option>
        </select>
      </div>
      <div class="field">
        <label for="poll-interval">状态刷新间隔（秒，1–60）</label>
        <input
          id="poll-interval"
          type="number"
          min="1"
          max="60"
          bind:value={draft.poll_interval_seconds}
          oninput={() => scheduleSave()}
          onblur={() => scheduleSave(true)}
        />
      </div>
    </div>
  </section>

  <section class="card settings-card full">
    <h2>全局快捷键（默认留空，不占用按键）</h2>
    <div class="field-row">
      <div class="field">
        <label for="sc-capture">立即回看最近画面</label>
        <div class="input-with-btn">
          <input
            id="sc-capture"
            readonly
            value={recordingShortcut === "shortcut_capture_recent"
              ? "请按下快捷键…"
              : draft.shortcut_capture_recent || "未绑定"}
            onfocus={() => beginShortcutCapture("shortcut_capture_recent")}
            onblur={() => endShortcutCapture("shortcut_capture_recent")}
            onkeydown={(e) => handleShortcutKeydown(e, "shortcut_capture_recent")}
          />
          <button
            disabled={busy || !draft.shortcut_capture_recent}
            onclick={() => clearShortcut("shortcut_capture_recent")}
          >
            清除
          </button>
        </div>
      </div>

      <div class="field">
        <label for="sc-latest">打开上次导出的回放</label>
        <div class="input-with-btn">
          <input
            id="sc-latest"
            readonly
            value={recordingShortcut === "shortcut_open_latest"
              ? "请按下快捷键…"
              : draft.shortcut_open_latest || "未绑定"}
            onfocus={() => beginShortcutCapture("shortcut_open_latest")}
            onblur={() => endShortcutCapture("shortcut_open_latest")}
            onkeydown={(e) => handleShortcutKeydown(e, "shortcut_open_latest")}
          />
          <button
            disabled={busy || !draft.shortcut_open_latest}
            onclick={() => clearShortcut("shortcut_open_latest")}
          >
            清除
          </button>
        </div>
      </div>
    </div>
    <p class="hint-text">
      点击输入框后直接按下目标按键或组合键（例如 <code>F8</code> 或 <code>Ctrl+Alt+R</code>）；按 <code>Esc</code> 取消，按 <code>Backspace</code> 清除。
    </p>
  </section>
</div>
