# RecallPlay

RecallPlay 是面向游戏防漏信息场景（如《第五人格》模仿者模式）的本地桌面回放助手。OBS 负责捕获与编码，RecallPlay 负责双轨回看与自动清理。

## 双轨模型

- **内存回放轨（OBS Replay Buffer）**：用于“**看最近 3 分钟**”的零盲区救急回看。点击后立刻从 OBS 内存导出为临时文件并打开播放器；可一键点击“保留此片段”移入 `saved/` 长期保存，其余临时文件按数量上限自动清理。
- **分片时间轴轨（OBS 分片录制，可选）**：用于“**看更早之前的**”回溯与复盘。RecallPlay 扫描分片目录串成连续时间轴，支持按**分片数量 / 时长 / 容量上限**自动清理最老的已封口分片；开启左侧“**锁定保留**”开关时暂停自动清理。

> 已移除旧版的“对局（Session）”状态机、历史会话列表（`session.json`）以及全局快捷键注册（避免与游戏冲突），窗口内支持按 `Esc` 关闭播放器。

## 界面结构（Claude 风格深浅双主题）

- **左侧可收起/展开导航栏**：切换 `回看工作台` / `已保留回放` / `设置与 OBS`，底部集中显示 OBS 与两轨状态、`锁定保留` 开关以及 **浅色 / 深色主题切换**。
- **回看工作台（默认页）**：上方主卡一键“看最近 3 分钟”，下方常驻连续时间轴，点击任意分片即可播放并拖动进度条。
- **已保留回放**：分开管理已保留片段（`saved/`）与临时回放（`temp/`）。
- **设置与 OBS**：独立设置页面，集中配置 OBS 连接与输出控制（测试连接、从 OBS 读取录像目录、启停两轨、立即分割当前分片）、双轨目录、保留文件数量与容量/时长上限。

## OBS 建议配置

1. 在 OBS 中开启 WebSocket 服务器。
2. 建议将 OBS 录制格式设为 **Fragmented MP4 (`.mp4`)**，便于时间轴分片秒开和拖动进度条。
3. 可在 OBS 中启用“自动按时间分割文件”（例如每 60 秒），或在 RecallPlay 设置页手动触发“立即分割分片”。
4. RecallPlay 只停止由自己启动的 OBS 输出，不会误关你在 OBS 中手动启动的录制或 Replay Buffer。

## 便携数据目录（Portable）

RecallPlay 默认将配置与视频统一存放在项目/程序目录下的 `data/`（已加入 `.gitignore`，不污染系统 `Videos` 或 `%APPDATA%`）：

- `data/settings.json`：应用配置
- `data/Replays/temp/`：内存轨导出的临时回放
- `data/Replays/saved/`：手动保留的回放片段
- `data/Segments/`：分片时间轴录像目录（也可在设置页改为 OBS 实际录像目录）

## 项目结构

- `src/App.svelte`：应用壳、页面切换、状态轮询与主题持久化。
- `src/lib/Sidebar.svelte`：可收起/展开左侧导航栏。
- `src/lib/TimelineView.svelte`：连续时间轴视图。
- `src/lib/ReplayPlayer.svelte`：统一可拖动播放器覆盖层。
- `src/lib/SavedReplaysPage.svelte`：已保留与临时回放管理页。
- `src/lib/SettingsPage.svelte`：独立设置与 OBS 控制页。
- `src/styles.css`：Claude 风格浅色/深色双主题 CSS 变量样式。
- `src/api.ts`、`src/types.ts`：Tauri 命令封装与前后端严格对齐的类型定义。
- `src-tauri/src/lib.rs`：Tauri 命令入口与双锁状态协调。
- `src-tauri/src/obs.rs`：OBS WebSocket v5 客户端（认证、复用、分片分割）。
- `src-tauri/src/replay.rs`：临时回放等待、自动淘汰与保留管理。
- `src-tauri/src/timeline.rs`：分片扫描、时间轴汇总、保留策略与安全清理。
- `src-tauri/src/settings.rs`：双轨设置校验、旧版兼容加载与本地持久化。

## 开发验证

```powershell
npm run build

cd src-tauri
cargo check
cargo test
```

构建便携版可执行文件前关闭 RecallPlay（会自动定位本机 MSVC 并复制到项目根目录 `RecallPlay.exe`，数据落在同级 `data\`）：

```powershell
# Debug 便携版（构建快）
npm run build:portable

# Release 便携版（体积小、性能好）
npm run build:portable:release
```
