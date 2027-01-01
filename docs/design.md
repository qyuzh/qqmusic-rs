# 设计：QQ Music RS 桌面客户端

> 本文记录跨模块边界、核心概念、关键流程、不变量和设计取舍。用户行为与验收标准见 [requirements.md](requirements.md)，用户使用说明见 [README.md](../README.md)。

## 目标与非目标

- 目标：
  - 让协议、会话、后台服务和 GPUI 界面解耦，核心库可以脱离桌面栈编译；
  - 让登录会话、自动续期、音频和单实例生命周期在主窗口关闭后继续工作；
  - 让网络、音频等阻塞能力离开 GPUI 主线程，通过明确的事件通道回到界面；
  - 为后续增加接口、页面、播放器能力和缓存策略保留稳定扩展点。
- 非目标：
  - 不实现腾讯客户端协议之外的鉴权绕过、DRM 绕过或内容授权；
  - 不预先为每个模块制造 trait、泛型或独立 crate；
  - 不把桌面窗口状态和协议领域状态混在一起；
  - 当前不提供独立后台 daemon、跨平台系统托盘抽象或云同步。

## 核心概念与职责

- `bootstrap`：进程边界模块。`mod.rs` 负责入口调度、单实例启动结果解析和 `AppServices` 组装，`cli.rs` 解析启动模式，`diagnostics.rs` 承载冒烟/会话刷新入口，`window.rs` 管理主窗口与尺寸持久化，`lifecycle.rs` 统一处理应用命令、单实例生命周期和退出顺序。
- `AppServices`：进程级服务容器。通过 `AppServices::start(StorageLocations)` 使用显式存储位置创建 Tokio runtime、`MusicClient`、`AudioCache`、`TrackAudioService`、`WechatLoginService`、`SessionManager`、`SessionSupervisor` 和服务事件接收端；不再在构造函数内隐式回退目录，致命初始化错误返回调用方。生命周期长于任意主窗口，避免窗口重建时重复创建连接和后台任务。
- `StorageLocations`：进程存储位置值对象。把配置目录、缓存目录映射为 session 文件、音频目录和缓存索引路径；默认位置解析与临时目录回退策略由 bootstrap 决定，损坏的 `session.json` 仅报告警告并按未登录启动，不自动删除。
- `SessionSupervisor`：唯一的后台会话续期服务。定时检查会话、调用 refresh、比较替换当前会话、持久化轮换凭证，并通过 `SessionEvent` 报告 `Ready`、`Refreshed`、`RefreshFailed`。
- `MusicClient`：QQ 音乐协议边界。封装 HTTP 客户端、Cookie Jar、会话读写、CGI 调用，以及搜索、登录、歌单、音源和歌词等领域方法；不依赖 GPUI。
- `SessionStore`：会话持久化边界。读写 `session.json`，负责 Unix 私有权限和替换写文件，不负责登录流程或业务状态转换。
- `SessionManager`：会话变更策略边界。统一处理登录激活、退出清理、资料更新和 refresh 提交：先更新 `MusicClient` 的原子内存会话以阻止迟到 refresh，再写入 `SessionStore`；持久化失败会向调用方报告，但不会把已生效的内存状态伪装成未发生。
- `QqMusicApp`：GPUI 应用实体。持有 `window`、`navigation`、`search`、`library`、`album_views`、`artist_views`、`playback`、`cache`、`lyrics`、`session` 等根状态容器以及窗口绑定控件；构造时只恢复初始 UI 状态，通过 `AppServices` 响应用户操作，通过 `AppEvent`/`AudioEvent` 更新自己，不负责启动音频线程、事件桥或初始缓存刷新。
- `UiRuntime`：UI 运行时装配边界。由 bootstrap 在应用启动时创建，负责建立 `AppEvent`/`AudioEvent` 通道、启动音频线程、把会话事件并入 `AppEvent`、启动同时消费两类事件的单一 GPUI 事件泵、初始化音量并触发首次缓存刷新；同时保留音频句柄和事件 task，退出时停止音频并取消事件泵。`UiRuntime` 由 `Lifecycle` 持有直到退出命令结束命令循环。
- `PlaybackQueue`：播放队列纯状态机。负责当前下标、随机历史、手动上一首/下一首、自动推进、拖拽重排、下一首播放、移除和清空，不接触 GPUI、网络或磁盘。
- `PlaybackMode` / `PlaybackSnapshot` / `PlaybackPersistence`：播放状态恢复边界。顺序播放、随机播放和单曲循环的推进规则在 `playback/mode.rs`；`playback/store.rs` 将模式、音量、完整队列、当前下标、上次播放曲目和播放进度规范化后写入 `playback.json`，后台合并连续写入，旧版只含 `mode` 的文件仍可读取。音频路径和随机历史不持久化。
- `UserHistory` / `UserHistoryPersistence`：本地使用记录边界。保存去重且有上限的最近播放曲目和搜索历史到 `history.json`，使用后台串行写入；不保存登录凭证或播放队列。
- `AudioCache`：本地音频缓存边界。管理 `audio/` 音频文件与 `cache.json` 元数据，负责预留唯一临时路径、原子提交/丢弃、完整性检查、LRU 清理、固定保留、离线查找和容量限制；`MusicClient` 只向调用方指定的临时路径下载，不决定最终缓存路径，也不负责播放解码。
- `TrackAudioService`：音频获取策略边界。组合 `MusicClient` 的远端流解析/下载与 `AudioCache` 的本地选择，统一负责优先精确缓存、下载提交以及播放失败时回退任意缓存的规则；不处理 GPUI 状态、事件 generation 或缓存索引格式。
- `WechatLoginService` / `QrLoginAttempt`：微信扫码登录流程边界。负责创建二维码、写入临时图片、维护 `last=404` 光标、轮询与间隔，以及用一次性 code 交换 session；只输出有意义的登录状态变化，不处理 GPUI 状态、generation 或账号页面刷新。
- `persistence`：共享的普通 JSON 持久化工具。为窗口尺寸、播放快照、使用记录和缓存索引提供同步/异步原子读写；`SessionStore` 因需要私有权限和独立凭证规则而保留自己的写入实现。
- `AudioHandle` / `AudioCommand` / `AudioEvent`：音频线程边界。UI 发送播放、暂停、切歌、跳转和音量命令，音频线程解码播放并回传进度、结束、错误和不可用事件。
- `AppCommand` / `single_instance`：桌面适配边界。托盘和 Unix Socket 都把用户意图归一为 `AppCommand`，不直接依赖窗口或 UI 状态。`connect_or_create` 只在已有实例时返回 `ExistingInstance` 控制句柄，否则创建持有锁和监听线程的 `PrimaryInstance`；调用方通过 `ExistingInstance::show_window` 控制已有实例，或运行新建的主实例。
- `WindowLayout` / `WindowLayoutStore`：主窗口几何偏好边界。保存普通状态下与 `WindowOptions.window_bounds` 相同坐标空间的平台外边界宽高（Linux 下包含客户端阴影预留），读取时校验范围，恢复时由当前显示器重新居中；不保存屏幕坐标。不能保存 `inner_window_bounds()` 再当作外边界回填，否则每次重开都会因阴影内缩。
- `ui/`：GPUI 呈现与交互层。`mod.rs` 保存根实体和根布局，`state/` 按领域持有导航、分页、搜索、曲库、播放、缓存、歌词、会话和窗口状态；`controller/` 按领域消费事件并启动后台任务；`pages/`、`components/`、`panel/` 负责页面、公共组件和右侧面板渲染；`events.rs` 定义界面事件。
- `qqmusic/`：协议和领域层。`client.rs` 是 CGI/comm/会话核心，`auth.rs` 是扫码与 refresh；`catalog/{search,album,singer,song,lyrics,media}.rs` 与 `library/{profile,playlists,daily}.rs` 按领域扩展 `MusicClient`；`playback.rs` 负责音源解析与纯下载；`transport.rs` 放协议常量与 URL 安全；`parsing/{track,collection,lyrics}.rs` 做纯响应规范化；`models.rs` 放领域类型。

## 依赖方向与 Feature 边界

```text
bootstrap ──► AppServices ──► SessionSupervisor ──► SessionManager ──► MusicClient ──► qqmusic ──► transport / parsing
     │             │                                      └────────────► SessionStore
     │             ├──────────────► TrackAudioService ──► MusicClient / AudioCache
     │             ├──────────────► WechatLoginService ─► MusicClient
     │             ├──────────────► session
     │             └──────────────► async channels / Tokio runtime
     ├──► ui ─────► AppServices / playback / audio / lyrics / session
     ├──► app_command ◄── tray / single_instance
     ├──► window_layout / user_history / persistence
     └──► gpui-kit (desktop feature)
```

必须保持的边界：

- `qqmusic/`、`audio.rs`、`audio_cache/`、`lyrics.rs`、`session.rs`、`app_services.rs`、`session_supervisor.rs`、`playback/`、`persistence.rs` 不依赖 GPUI 或桌面专用 crate。
- `desktop` feature 负责引入 GPUI、托盘和图像/图标相关依赖；关闭它时核心库仍可通过 `cargo check --no-default-features --lib`。
- `ui/` 不拼装 QQ 音乐 JSON，不拥有 Tokio runtime，也不启动自动续期循环。
- `tray` 和 `single_instance` 只产生 `AppCommand`；窗口显示确认、播放控制和退出顺序由 bootstrap/lifecycle 消费命令后处理。
- `ui/controller` 通过 `TrackAudioService` 请求可播放或已缓存音频，不直接编排流地址解析、临时下载、提交和离线回退；`MusicClient` 仍只负责协议，`AudioCache` 仍只负责本地存储生命周期。
- `transport.rs` 不包含领域模型解析；`parsing/` 不发网络请求；`qqmusic/playback.rs` 不拼装缓存路径；`main.rs` 只调用 `bootstrap::run()`。
- 新增 QQ 音乐能力优先在 `qqmusic/` 增加领域方法，再由 `ui/events.rs` 增加事件、`ui/controller/` 对应领域模块触发任务，避免把协议逻辑散落到页面渲染代码。

## 关键流程与不变量

### 进程启动与单实例

1. `bootstrap::run()` 先初始化日志，再由 `bootstrap/cli.rs` 将参数解析为正常启动、冒烟测试或会话刷新三种模式。
2. `bootstrap::run_desktop` 直接编排启动分支并调用 `connect_or_create`：已有存活实例时取得 `ExistingInstance`，再调用 `show_window` 发送 Socket 命令并等待主窗口显示和激活确认后退出；没有实例时取得 `PrimaryInstance`，清理崩溃遗留的 Socket 并绑定 `instance.sock`。只有取得主实例或进入无协调降级时，才创建 `AppCommand` 通道和 quitting 状态并启动监听线程，再由 `DesktopApplication::new` 组装运行依赖。若旧实例正在启动或退出，解析过程会短暂重试；超时则退出以避免重复启动，其他协调错误由 bootstrap 记录警告后允许无单实例保护继续运行。
3. 退出时先标记 shutting down、停止监听并移除 Socket，然后才释放文件锁，因此新实例能立即接管，旧实例之后的析构也不会再修改已属于新实例的路径。为避免 GNOME 的 systemd scope 在转发进程过快退出时误报启动失败，收到激活确认后转发进程会保留一个短暂退出宽限。
4. 主进程先解析 `StorageLocations`；标准 XDG 目录不可用时记录警告并显式选择临时路径，再调用 `AppServices::start`。服务初始化失败则记录错误并停止启动；成功后调用 `UiRuntime::start` 创建纯状态 `QqMusicApp` 实体并装配音频/事件运行时。`UiRuntime` 的 task 句柄交给 `WindowManager`/`Lifecycle` 所在的进程生命周期持有。
5. 启动托盘服务；托盘与主实例监听器共享同一个 `AppCommand` 通道，由 bootstrap 的命令循环交给 `Lifecycle`。未指定 `--hidden` 时由 `WindowManager` 打开并激活主窗口，`--hidden` 时仅驻留托盘。

不变量：同一用户会话最多只有一个应用实例；主实例资格由文件锁保证，旧实例退出不得删除新实例的 Socket；只有主窗口完成显示/激活确认后转发进程才返回成功；窗口、托盘和后台服务共享同一个 `AppServices`，而不是每个窗口各自创建一套 runtime/client。

### 窗口生命周期与尺寸

1. GPUI 使用 `QuitMode::Explicit`。关闭主窗口时只清理窗口句柄和窗口绑定控件，不结束进程、音频线程或续期服务。
2. `WindowManager` 保存可移除的主窗口句柄；再次从托盘或单实例唤醒时，已有窗口调用 `activate_window` 切到前台，已关闭的窗口则重新创建并由 Mutter 按首次 map 的焦点策略处理。重开窗口不额外调用 `activate_window`，避免创建可能残留的 `MetaStartupSequence`：Mutter 对带 `app_id` 的 xdg-activation token 会建立启动序列，若应用在其完成前退出，`ShellApp` 会在 15 秒超时前一直处于 `STARTING`，阻塞后续启动并让全局光标保持 `WAIT`。桌面入口关闭 `StartupNotify`；由于 GNOME Shell 的 `ShellApp` 缓存失效判断不比较 `StartupNotify`，入口同时使用绝对 `Exec=/usr/bin/qqmusic-rs`，让升级后的现有会话重新加载桌面项。
3. `QqMusicApp` 通过 `observe_window_bounds` 跟踪普通状态下的平台窗口外边界尺寸；最大化或全屏期间保留上次普通尺寸。
4. 关闭窗口或从托盘退出时，`WindowManager` 将最新尺寸交给后台阻塞任务写入配置目录下的 `qqmusic-rs/window.json`；下次打开窗口时读取、校验并居中创建，窗口位置不持久化。播放模式、音量、当前队列、上次播放曲目和播放进度在变更时由后台阻塞任务原子写入 `playback.json`，播放中至少每 5 秒刷新进度，启动时恢复；写入会合并连续更新并始终读取最新快照，避免拖动音量滑块时堆积大量磁盘写入。最近播放和搜索历史同样在变化时异步写入 `history.json`，启动时读取并做去重、截断。

不变量：界面状态（搜索词、音量、队列、账号、最近播放）属于 `QqMusicApp`，窗口控件属于当前 Window；窗口销毁不得导致后台服务或会话丢失。

### 微信登录与账号加载

1. `WechatLoginService::start` 通过 `MusicClient::create_wechat_qr` 生成二维码并保存本地图片，返回持有协议光标的 `QrLoginAttempt`；控制器只收到本地图片路径并交给 GPUI 渲染。
2. 控制器反复调用 `QrLoginAttempt::next_event`；服务内部处理等待间隔、首次 `Scanned` 上报、后续 `last=404` 光标，以及授权后的 code→session 交换，只返回 `Scanned`、`Exchanging`、`Confirmed`、`Expired` 或 `Cancelled`。
3. `QrConfirmed` 通过 `SessionManager::activate` 先安装内存 session 再持久化；持久化失败会作为提示显示，但当前进程仍可使用已登录会话。随后更新账号显示并加载用户信息和歌单。
4. 每次打开/关闭/重生成二维码都会递增 `AtomicU64` generation 并中止上一条登录 task；旧轮询结果不能覆盖新的登录状态。

不变量：二维码 uuid、code、musickey 和 refresh 凭证不进入日志；窗口销毁或登录浮层关闭不能把旧扫码结果写回当前会话。

### 会话续期

1. `SessionSupervisor` 在启动时检查当前会话，必要时先 refresh，再发送 `SessionEvent::Ready`。
2. 服务每 5 分钟检查一次：有 `expires_at_ms` 且距到期不足 1 小时时续期；没有过期时间时每 6 小时尝试一次；失败后 30 分钟再试。
3. refresh 同时尝试 Web 与 Android 线路；`SessionManager::commit_refresh` 使用 `MusicClient::replace_session_if_matches` 做凭据比较替换，只有仍匹配时才持久化，确保迟到的响应不会覆盖退出登录或重新扫码产生的新会话。
4. 监督器提交轮换后的 session 并发送 `Refreshed`；持久化失败会记录警告，但内存中的新凭据仍继续使用。UI 只更新账号显示和错误状态，不自行写回会话。启动检查和显式 `refresh_now()` 的认证错误通过 `RefreshFailed` 通知 UI 重新登录；周期性检查失败会记录日志并按 30 分钟退避，后续 API 认证错误可再次触发即时续期。

不变量：自动续期只有一个后台所有者；会话替换必须基于旧凭据比较，不能在旧请求完成后无条件覆盖当前会话。

### 搜索、播放与音频

1. 用户操作由 `QqMusicApp` 转成命令，网络请求在 `AppServices.runtime` 上执行，结果以 `AppEvent` 返回。
2. 搜索优先请求桌面搜索接口，限流或空结果时回退到公开 Web 接口；原始响应先在协议层规范化，再变成 `Track`/`SearchResult`。
3. 播放流程通过 `TrackAudioService::resolve_for_playback` 获取音频：服务先按偏好音质查询本地缓存；命中精确且完整的缓存时直接返回，不再请求音源 URL。未命中时由服务依次调用 `MusicClient::stream_url`、`AudioCache::prepare_download`、`MusicClient::download_to` 和 `AudioCache::commit_download`；下载失败时丢弃临时文件，网络或音源失败时再回退到任意可用缓存。UI 只把返回结果交给 `AudioHandle`。进度条拖动和歌词行点击由 UI 钳制到有效时长后发送 `SeekMs`，音频线程通过 `AudioEvent` 回传进度、暂停、结束和错误。拖动期间 UI 保留本地预览位置，避免旧进度事件把滑块拉回。
4. 播放模式只影响队列推进：顺序播放到队尾停止，随机播放选择不同曲目并维护上一首历史，单曲循环在 `Ended` 时重播已缓存的当前音频；手动上一首/下一首仍执行切歌。启动时从 `PlaybackSnapshot` 恢复模式、音量、队列、当前项、上次曲目和播放进度，但保持暂停且不持有音频路径；用户首次点击播放时才重新解析缓存或在线音源，并通过 `AudioCommand::PlayFile.start_position_ms` 在音频线程开始播放前完成 seek。
5. 搜索采用 generation 丢弃过期响应；加载更多时按 MID 去重追加。每日推荐使用内存缓存按自然日复用，刷新时丢弃迟到的旧响应。
6. 歌手/专辑名点击进入详情页，当前页面整体压入 `nav_history`，返回时恢复上一级状态。专辑页通过 `AlbumSongList` 自动翻页收集全部曲目；歌手页首屏加载 50 首，后续按页追加或一次加载剩余页，使用 generation 丢弃已退出详情页的迟到响应。
7. 队列拖拽、下一首播放、移除和清空都调整 `queue_index` 并清理随机播放历史；移除当前曲目时播放下一个，清空队列时停止音频。队列操作、切歌成功、暂停、跳转、曲目结束和停止播放都会刷新 `PlaybackSnapshot`；播放进度事件每 5 秒触发一次后台快照写入，退出时再补一次最新快照写入。
8. `AudioCache` 将音频文件放在缓存目录、将上限/固定状态/曲目元数据放在配置目录，并独占临时文件命名、原子提交和最终文件替换；刷新时扫描并校正文件与索引，提交下载或调整上限时按 `last_accessed_secs` 清理未固定项，固定项始终跳过淘汰。
9. 封面由后台下载到缓存，再由 GPUI 渲染本地文件；侧边栏最近播放、歌单、搜索、每日推荐、专辑/歌手详情、缓存和队列使用虚拟列表，只创建可见行并只解码可见封面。

不变量：GPUI 主线程不阻塞网络、缓存磁盘读写和音频；没有可用音频设备时应用仍可启动，界面显示不可用状态；播放队列和当前播放状态保存在应用实体中并持久化为 `PlaybackSnapshot`；恢复后的曲目不得被误当作已加载音频源，恢复进度必须钳制到曲目时长并在首次播放时 seek；旧搜索、旧每日推荐和旧播放请求不得覆盖新状态；固定缓存不得被自动清理。

### 托盘与退出

1. 托盘线程运行 `ksni` StatusNotifierItem 服务，菜单只发送 `AppCommand`，不直接操作 GPUI 或会话。
2. GNOME AppIndicator 扩展在派发托盘菜单项 `clicked` 前会调用 `ProvideXdgActivationToken`；在 GNOME/Wayland 下，该 token 实际是 X11 startup-notification ID。`ksni` 将 token 交给菜单回调，托盘通过 X11 `_NET_STARTUP_INFO_BEGIN` / `_NET_STARTUP_INFO` 广播 `remove: ID=<token>` 结束对应的 `MetaStartupSequence`。若不完成，Mutter 会在 15 秒超时前保持全局 `WAIT` 光标和 `ShellApp` 的 `STARTING` 状态，即使进程已经退出，也会阻塞下一次启动。
3. `Lifecycle` 消费托盘和单实例监听器共同产生的 `AppCommand`；`ShowWindow` 复用 `WindowManager` 的创建/唤醒路径，播放控制和退出命令在 GPUI 主线程执行。
4. 退出顺序集中在 `Lifecycle`：标记 quitting → 停止单实例监听并移除 Socket → 释放单实例锁 → 保存最新窗口尺寸 → `QqMusicApp::flush_state` 刷新播放与历史状态 → `UiRuntime::shutdown` 停止音频并取消事件泵 → 停止 `SessionSupervisor` → 调用 `App::quit()`。

不变量：关闭窗口不是退出；只有托盘“退出 QQ Music RS”或显式进程终止才结束整个驻留进程；所有托盘激活 token 必须在命令派发前完成，不能遗留启动反馈副作用。

## 关键决策与取舍

- **进程内后台服务，而不是独立 daemon**：复用已常驻的托盘进程、音频线程和会话状态，减少 IPC 与安装复杂度；代价是只有托盘/进程存活时后台续期才运行。
- **已有实例控制与主实例服务分离**：`single_instance` 用 `ExistingInstance` 封装对已有进程的控制，用 `PrimaryInstance` 封装当前进程持有的锁和监听线程；托盘和单实例监听器只通过 `AppCommand` 接入 bootstrap，避免适配层了解 UI 确认和窗口创建细节。
- **`AppServices` 跨窗口存活**：避免窗口重建导致 HTTP 客户端、runtime 和会话监督器重建；代价是 bootstrap 必须明确管理服务生命周期。
- **存储路径与回退策略归 bootstrap**：`AppServices::start` 只接受显式 `StorageLocations` 并返回致命启动错误；是否回退临时目录、如何处理损坏 session 文件在进程边界记录并决定，便于测试注入临时存储且不让服务容器读取隐式环境路径。
- **UI 状态构造与运行时生命周期分离**：`QqMusicApp::new` 只恢复状态，`flush_state` 只保存状态；`UiRuntime::start` 显式启动音频线程、事件泵和首次缓存刷新，`UiRuntime::shutdown` 对称停止自己启动的资源。事件泵直接汇聚 `AppEvent` 与 `AudioEvent`，避免为同一 UI 线程再增加转发任务和中间队列；进程级 `SessionSupervisor` 由 `Lifecycle` 显式停止。
- **单实例采用文件锁 + Socket 握手**：文件锁由内核在崩溃时自动释放，负责确定唯一的 Socket 所有者；Socket 只负责传递唤醒/退出命令和等待窗口激活确认。这样可以把“旧实例清理 Socket”和“新实例接管 Socket”串行化，避免退出后立即启动时出现误删 Socket 或转发进程过早退出。
- **显式会话监督器 + 比较替换**：把 refresh 的定时、退避和持久化集中在一个所有者，避免 UI 和后台同时刷新；代价是增加命令/事件通道，需要用测试覆盖时序。
- **会话变更统一归 `SessionManager`**：登录激活、退出、资料更新和 refresh 提交都遵循“先改内存、后写磁盘”的顺序；UI 与监督器不再分别协调 `MusicClient` 和 `SessionStore`，持久化错误也能返回调用方显示。
- **本地文件会话存储（当前阶段）**：原型阶段使用 0600 权限的 JSON 文件，便于排查和跨平台；后续应迁移到系统钥匙串并收紧密码学边界。
- **封面本地缓存**：GPUI 原生远端图片能力有限且不便控制网络边界，因此由 Rust 下载后渲染本地文件；代价是需要后续增加容量和失效策略。
- **音频缓存与索引分离**：音频文件留在缓存目录，便于清理和迁移；小型索引放在配置目录，保存可读的曲目元数据、上限和固定状态。启动和进入缓存页时扫描校正，避免索引与文件漂移。
- **缓存文件生命周期归 `AudioCache`**：`MusicClient` 只对给定 URL 执行下载并写入指定路径，不感知缓存目录、命名规则、索引或 LRU；这样协议层和本地存储层可以独立测试，也让并发下载和原子替换只有一个所有者。
- **音频获取策略归 `TrackAudioService`**：播放和手动缓存共享“选择音质、命中缓存、下载提交或离线回退”的组合规则，因此由独立服务持有该策略；UI controller 只维护加载状态、generation 和展示文案，避免两处下载流程漂移。
- **微信登录协议与 UI 状态分离**：二维码文件、轮询间隔和扫码光标属于登录流程，集中由 `WechatLoginService`/`QrLoginAttempt` 持有；会话控制器只负责 task 生命周期、generation 过滤和将领域事件映射为界面状态。
- **纯状态逻辑离开 GPUI**：队列推进和分页状态机不依赖 GPUI、网络或文件系统，UI 只绑定渲染与事件；控制器按领域拆分后，每个模块只处理自己的后台任务和事件状态转换。
- **暂不引入 `MusicProvider` trait**：当前只有一个 QQ 音乐来源，先用 `MusicClient` 的领域 impl 保持简单；出现第二数据源或需要完整测试替身时再抽象。
- **只持久化窗口尺寸，不持久化位置**：显示器和缩放变化后旧坐标可能把窗口放到屏幕外；用当前显示器居中恢复更可靠。保存和恢复必须使用同一套平台窗口边界坐标（`WindowOptions.window_bounds`），避免客户端阴影在每次重开时被重复扣除。
- **Linux 显示后端优先 Wayland 并允许 X11 回退**：自动模式先让 GPUI 使用原生 Wayland；仅当主窗口创建失败且 X11 可用时，通过平台 `request_windowing` 切换到 X11/XWayland 并重试一次。`QQMUSIC_DISPLAY_BACKEND=wayland|x11` 可显式锁定后端并关闭自动回退，避免修改进程环境变量这种线程不安全方式。
- **播放队列与播放器状态统一持久化**：`playback.json` 保存模式、音量、队列、当前下标、上次曲目和播放进度，保证重启后界面与队列可继续使用；不保存音频路径，因为它会过期；播放进度随快照保存并钳制到曲目时长，恢复后由用户点击播放重新解析音源并从上次进度继续。连续音量和进度更新通过单写者合并，避免高频事件造成重复磁盘写入。
- **核心库与桌面 feature 分离**：让协议、会话和音频相关逻辑可以在无 GPUI 环境下编译和测试；代价是新增桌面依赖时必须通过 feature 显式引入。

## 当前约束与演进方向

- 会话存储还不是系统钥匙串；`session.json` 的原子写入、错误传播和跨进程刷新互斥是下一阶段需要强化的边界。
- 周期性自动续期失败目前主要通过日志和退避处理；后续需要为非模态错误状态和重新登录提示定义更完整的 UI 反馈。
- 音频缓存已有容量上限、固定保留和 LRU 清理；封面缓存目前仍没有容量上限，后续需要复用类似的清理策略。
- `MusicClient` 仍直接承担协议与领域扩展；出现第二数据源或复杂 UI 测试需求时再引入 provider 抽象。
- 系统媒体键、本地曲库、歌单编辑和自动更新不属于当前基线。
- 详细的开发命令、质量门槛和修改边界由仓库根目录的 [AGENTS.md](../AGENTS.md) 规定。
