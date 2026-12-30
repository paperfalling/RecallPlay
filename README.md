# RecallPlay

RecallPlay 是 OBS 的本地桌面控制器。OBS 负责整局录制与 Replay Buffer，RecallPlay 负责保存、播放和管理即时回放片段；它不捕获游戏画面，也不移动或归档 OBS 的整局录像。

## 使用流程

1. 在 OBS 中配置好游戏或窗口捕获，并启用 WebSocket 服务器。
2. 在 RecallPlay 右上角打开“设置”，填写 OBS 地址、端口和密码，选择回放保存目录与时长，然后保存设置。
3. 点击“连接 OBS”，再点击“开始对局”。根据设置，RecallPlay 会启动尚未运行的录制或 Replay Buffer；已经由 OBS 手动启动的输出只会复用。
4. 按 `F8` 或点击“保存最近 N 秒”保存回放。播放器在主窗口覆盖层中打开，不会创建独立窗口。
5. 按 `F10` 或点击“结束对局”结束当前会话。RecallPlay 只停止它自己启动的 OBS 输出。

## 快捷键

| 按键 | 功能 |
| --- | --- |
| `F8` | 保存 OBS Replay Buffer，并打开新片段 |
| `F9` | 打开最近一次保存的片段 |
| `F10` | 开始或结束当前对局 |
| `Esc` | 关闭播放器覆盖层或设置抽屉 |

快捷键被其他软件占用时，界面按钮仍可使用。

## 工作区

- 顶栏显示 OBS 连接、录制和 Replay Buffer 的实际状态。状态刷新只复用已有 WebSocket，不会在后台重新连接。
- 右侧“当前对局”栏可以收起，展开状态下可拖拽左侧分隔线调整宽度。
- 下方“最近记录”栏可以收起，展开状态下可拖拽顶部把手调整高度。
- `F8` 和 `F9` 打开的播放器默认收起片段栏与历史栏，方便观看；可在播放器内手动展开。
- 设置使用右侧抽屉。对局进行中，连接、保存目录、时长和输出开关会锁定。

## 回放库与安全边界

- 默认回放库为 `视频\RecallPlay\Recordings`。
- 每次对局会创建一个日期时间目录，包含 `clips` 和 `session.json`。
- 历史库可以播放任意片段，也可以删除整个会话。删除操作只允许作用于 RecallPlay 回放根目录内的会话目录；活动会话不能删除。
- OBS 密码只用于 WebSocket 认证，不会被记录、输出或写入日志。

## 项目结构

- `src/App.svelte`：主窗口、设置抽屉、历史库和主窗口播放器交互。
- `src/styles.css`：工作区、拖拽分隔线和播放器的视觉布局。
- `src/api.ts`、`src/types.ts`：Tauri 命令调用与前后端数据类型。
- `src-tauri/src/lib.rs`：Tauri 命令、OBS 输出控制、会话和历史库协调。
- `src-tauri/src/obs.rs`：OBS WebSocket v5 协议、认证及连接复用。
- `src-tauri/src/session.rs`：回放文件稳定性等待、跨卷移动和会话清单。
- `src-tauri/src/settings.rs`：设置校验、默认回放目录和本地持久化。

## 开发验证

```powershell
npm run build

cd src-tauri
cargo check
```

构建调试可执行文件前关闭 RecallPlay：

```powershell
npm run tauri -- build --debug --no-bundle
```

生成位置：`src-tauri\target\debug\recallplay.exe`。
