# 架构与扩展指南

## 设计目标

重构后的代码按“核心能力可复用、协议细节可替换、UI 页面可拆分、后台事件可追踪”组织，优先解决以下问题：

1. 入口文件只负责启动，不承担业务逻辑。
2. 协议、解析、会话和 UI 不互相依赖。
3. 新页面、新接口、新播放器能力都通过独立模块扩展。
4. 默认构建包含桌面 UI；关闭 `desktop` feature 后可只编译核心库。
5. 网络和音频继续运行在独立线程，不阻塞 GPUI 主线程。

## 模块图

```text
src/
├── main.rs                      仅调用 bootstrap::run
├── lib.rs                       crate 入口与 desktop feature 边界
├── bootstrap.rs                 GPUI 应用、托盘窗口生命周期、smoke test
├── app_services.rs              进程级服务容器与依赖装配
├── session_supervisor.rs        独立后台会话续期服务与事件
├── tray.rs                      Linux StatusNotifierItem / AppIndicator 托盘
├── single_instance.rs           Unix Socket 单实例锁与唤醒
├── audio.rs                     音频线程、AudioCommand、AudioEvent
├── lyrics.rs                    LRC 解析与当前歌词行计算
├── session.rs                   会话模型、0600 权限持久化
├── ui/
│   ├── mod.rs                   QqMusicApp 状态定义、Render 根布局
│   ├── controller.rs            后台任务、事件处理、播放/登录/搜索状态机
│   ├── events.rs                AppEvent、UiError 与界面状态类型
│   ├── theme.rs                 调色板、字体与图标路径
│   ├── titlebar.rs              自绘标题栏与窗口按钮
│   ├── sidebar.rs               导航、快捷面板、最近播放、账号卡片
│   ├── workspace.rs             搜索页、音乐库页与统一工作区顶部
│   ├── components.rs            封面和歌曲行等复用组件
│   ├── right_panel.rs           歌词/队列标签面板
│   ├── player.rs                播放栏、进度与音量控制
│   └── login.rs                 微信扫码登录浮层
└── qqmusic/
    ├── mod.rs                   对外导出
    ├── models.rs                曲目、歌单、音质、歌词等领域模型
    ├── error.rs                 分层错误类型
    ├── transport.rs             URL、hash33、安全媒体地址、协议常量
    ├── parsing.rs               响应规范化与纯解析函数
    ├── client.rs                MusicClient 核心、会话、comm、CGI 调用
    ├── auth.rs                  二维码登录与 refresh
    ├── catalog.rs               搜索、歌曲详情、歌词、封面缓存
    ├── playback.rs              VKey 解析与音频下载缓存
    └── library.rs               用户信息、歌单与歌单曲目
```

## 依赖方向

```text
bootstrap ──► AppServices ──► SessionSupervisor ──► qqmusic ──► transport / parsing
     │             │                    │                 │
     │             ├──────────────► session              └──► Tokio runtime
     │             └──────────────► async channels
     └──► ui ─────► AppServices / audio / lyrics / session
              └──► gpui-kit (desktop feature)
```

约束：

- `qqmusic/`、`audio.rs`、`lyrics.rs`、`session.rs`、`app_services.rs`、`session_supervisor.rs` 不依赖 GPUI。
- `ui/` 只通过 `MusicClient` 的公开方法调用业务能力，不直接拼装 QQ 音乐 JSON。
- `ui/` 不拥有 Tokio runtime，也不启动自动续期循环；它只把用户操作转成服务命令并消费 `AppEvent`。
- `transport.rs` 不包含领域模型解析；`parsing.rs` 不发网络请求。
- `catalog.rs` / `playback.rs` / `library.rs` 都是对 `MusicClient` 的领域扩展 impl。
- `main.rs` 不承载 UI 或协议逻辑。

## 依赖注入边界

`MusicClient` 默认管理三套 HTTP 客户端：

- `api_http`：普通 API 请求
- `auth_http`：微信二维码页面与长轮询 Cookie Jar
- `download_http`：音频和封面等大文件下载

`AppServices` 在进程启动时创建一次，持有 Tokio runtime、`MusicClient`、`SessionStore`、`SessionSupervisor` 与服务事件接收端。GPUI 的 `QqMusicApp` 只持有 `Arc<AppServices>`、窗口绑定的 Input/Slider、音频句柄和 UI 状态；窗口关闭并重建时不会重建 HTTP 客户端、runtime 或续期监督器。

`SessionSupervisor` 通过命令通道接收 `refresh_now()` / `stop()`，通过独立事件通道发送 `SessionEvent::{Ready, Refreshed, RefreshFailed}`。`ui/events.rs` 将它映射成 `AppEvent`，因此协议层与后台服务不需要了解 GPUI。

后续如果需要接入本地曲库、第二个音乐源或测试替身，建议下一步引入：

```rust
pub trait MusicProvider: Send + Sync {
    fn search(...);
    fn stream_url(...);
    fn lyrics(...);
}
```

然后把 `AppServices` 中以及 controller 持有的 `MusicClient` 替换成 `Arc<dyn MusicProvider>`。当前暂不引入 trait，是为了避免在只有一个数据源时提前抽象。

## 新增功能的标准路径

### 新增 QQ 音乐接口

1. 在 `qqmusic/models.rs` 增加领域模型或复用已有模型。
2. 根据领域将方法放入 `catalog.rs`、`playback.rs` 或 `library.rs`。
3. 网络请求统一走 `MusicClient::call_cgi`，URL 统一走 `transport.rs`。
4. 响应解析优先放在 `parsing.rs`，并为畸形 JSON 加单元测试。
5. 在 `ui/events.rs` 增加 `AppEvent`。
6. 在 `ui/controller.rs` 触发 Tokio 任务、处理事件并更新 `QqMusicApp`。

### 新增页面

1. 在 `ui/events.rs` 的 `Page` 增加页面枚举。
2. 新建 `ui/<page>.rs`，写 `impl QqMusicApp` 的渲染函数。
3. 在 `ui/mod.rs` 注册模块并修改 `Render` 分发。
4. 在 `ui/sidebar.rs` 增加导航入口。
5. 页面逻辑尽量只读取状态、发出 controller 命令，不直接访问网络。

### 新增播放器能力

1. 在 `audio.rs` 增加 `AudioCommand` 变体。
2. 音频线程执行命令并返回 `AudioEvent`。
3. `QqMusicApp::handle_event` 更新播放状态。
4. `ui/player.rs` 只负责显示和发出命令。

## 托盘与窗口生命周期

- `QuitMode::Explicit`：最后一个窗口关闭时进程不退出。
- `QqMusicApp` Entity 由 bootstrap 长期持有，不随窗口销毁。
- `InputState` 与音量 Slider 绑定到当前窗口，窗口关闭后在新窗口通过 `bind_window` 重建；搜索关键词和音量值保存在 `QqMusicApp` 中。
- 托盘由独立的 `ksni` Tokio 线程提供，通过 `TrayCommand` channel 向 GPUI 主线程发送显示窗口、播放控制和退出命令。
- 关闭主窗口只销毁 GPUI Window；`AppServices`、Tokio runtime、续期监督器、音频线程、会话和队列继续存在。
- 只有托盘“退出 QQ Music RS”会停止音频并调用 `App::quit()`。
- 单实例监听 `$XDG_RUNTIME_DIR/qqmusic-rs/instance.sock`，第二次启动发送 `SHOW` 唤醒主窗口并退出；Listener 复用 `TrayCommand::ShowWindow`，窗口管理只有一条路径。

## 状态机边界

登录、搜索、播放和歌单加载都遵循：

```text
用户操作
  → controller 启动 Tokio 任务
  → 任务发送 AppEvent
  → handle_event 更新 QqMusicApp
  → GPUI repaint
```

二维码登录使用 `AtomicU64` generation：

- 重新生成二维码或关闭登录浮层时递增 generation。
- 旧轮询任务完成后不能覆盖新会话。
- 二维码路径按 generation 隔离，避免图片缓存串台。
- `SessionSupervisor` 是进程级后台服务，不随窗口销毁；启动时先检查会话并发送 `Ready`，之后每 5 分钟检查一次。
- 距 `musickey` 到期不足 1 小时时自动 refresh；没有 `expires_at_ms` 时每 6 小时尝试一次；失败后退避 30 分钟重试。
- 续期使用 `replace_session_if_matches` 比较旧凭据后再原子替换，避免迟到的 refresh 响应覆盖并发发生的退出登录或重新扫码结果。
- 续期结果由监督器写入 `MusicClient` 和 `SessionStore`，包括服务端轮换后的 `refresh_token` 与新的 `expires_at_ms`；UI 收到 `SessionRefreshed` 后只更新账号显示与错误状态。
- API 调用发现登录失效时，controller 只调用 `SessionSupervisor::refresh_now()`，不再自行创建续期任务。

## 构建与测试矩阵

```bash
# 完整桌面应用
cargo check --all-targets

# 仅核心库，不编译 GPUI 桌面栈
cargo check --no-default-features --lib

# 质量和测试
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

# 真实网络快速验证
cargo run -- --smoke-test
```

## 后续重构建议

1. **Provider trait**：出现第二个数据源或需要完整 UI 测试替身时，引入 `MusicProvider`。
2. **会话协调器**：当会话写入方继续增加时，将 client、store 与比较替换逻辑封装成 `SessionService`，统一串行化持久化。
3. **缓存策略**：把封面/音频缓存封装成 `CacheStore`，增加容量上限、LRU、失效清理。
4. **会话安全**：迁移到系统钥匙串，敏感字段使用 `secrecy` / `zeroize`。
5. **播放器进度拖动**：增加播放进度 Slider 与节流 seek 事件。
6. **UI 组件测试**：使用 gpui-kit 的测试驱动验证搜索输入、登录浮层、标签面板和播放栏。
