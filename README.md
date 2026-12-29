# QQ Music RS

一个使用 Rust、[GPUI Kit](https://crates.io/crates/gpui-kit) 和 QQ 音乐 Web/桌面前端协议实现的桌面音乐客户端原型。支持搜索、封面缓存、歌词、试听/播放队列、个人歌单，以及微信扫码登录。

> 仅用于个人学习和技术研究。项目不提供音乐内容或账号权益授权，不绕过 VIP、付费音质、地区限制或 DRM。公开分发前请自行确认腾讯平台规则、商标、版权和接口授权。

## 已实现

- **GPUI Kit 桌面界面**：深色三栏布局、自绘播放栏、登录浮层、中文界面与系统字体回退。
- **自绘窗口标题栏**：应用内最小化、最大化/还原、关闭按钮，支持拖动窗口；不依赖桌面环境的标题栏装饰。
- **关闭到托盘 / 后台驻留**：
  - 关闭主窗口只销毁视图，进程、登录会话、自动续期和音频继续运行；
  - Ubuntu 顶栏使用 StatusNotifierItem / AppIndicator 托盘图标；
  - 托盘菜单支持显示主窗口、播放/暂停、上一首、下一首和真正退出；
  - 只有托盘“退出 QQ Music RS”才会结束进程；
  - 单实例唤醒：重复启动会把已有实例的主窗口调出，然后第二个进程立即退出；
  - 支持 `--hidden` 参数，开机自启时直接驻留托盘。
- **搜索**：优先调用桌面搜索 RPC，遇到 `2001` 或空结果自动回退到公开 Web 搜索接口。
- **封面图片**：由 Rust 后台下载到本地缓存，再由 GPUI 从本地文件渲染，避免依赖 GPUI 原生远端图片 HttpClient。
- **歌曲详情与音源**：
  - 调用 `get_song_detail_yqq` 获取 `media_mid`；
  - 登录后优先请求 320K 高品，失败自动降级到 128K；模型层已预留 FLAC 入口；
  - 匿名状态尝试账号外的试听片段，空白试听文件会被识别并提示登录。
- **音频播放**：独立音频线程使用 Rodio/Symphonia 解码 MP3、FLAC、M4A，支持队列上一首/下一首、暂停/继续、进度事件。
- **音量控制**：播放栏提供静音、±10%、滑块和百分比显示。
- **歌词**：普通 LRC 与翻译解析、时间轴高亮；不实现受保护 QRC 的绕过解密。
- **微信扫码登录**：
  - 创建二维码并保存为本地 JPEG 供 GPUI 显示；
  - 带 `last=404` 游标的微信长轮询状态机；
  - 一次性 `code` 换取 `musickey` 会话；
  - 会话持久化与基于 `refresh_token` / `refresh_key` 的续期入口；
  - 支持 `refresh_token` 单独续期（微信网页扫码通常没有 `refresh_key`）；
  - 由独立的后台 `SessionSupervisor` 每 5 分钟检查一次，在到期前 1 小时自动续期并保存服务端轮换的新凭证；续期循环不依赖主窗口，关闭到托盘后仍继续运行；
  - 续期同时尝试 Web 与 Android comm 线路；
  - 当前实测：首次扫码 `musickey` 为 2 小时，自动刷新后新的 `musickey` 有效期为 72 小时；
  - 关闭客户端后再次启动会自动读取会话，不需要重复扫码。
- **个人音乐库**：登录后加载昵称、头像信息和账号歌单，点击歌单拉取曲目并加入队列。

## 界面与交互

新版界面按“导航 → 内容 → 详情”组织，减少固定面板对主要内容区的挤压：

- **顶部标题栏**：应用标识、登录状态、最小化、最大化/还原、关闭。
- **左侧导航栏**：
  - 搜索音乐 / 我的音乐；
  - 快捷面板入口：歌词、播放队列；
  - 最近播放列表，可直接点击再次播放；
  - 底部账号卡片与登录/退出入口。
- **中央工作区**：
  - 标题、登录状态和搜索框固定在顶部，在“我的音乐”页也可以直接搜索；
  - 搜索结果显示“当前加载数量 / 总数量”，提供“播放全部”；
  - 歌单页支持“查看 → 播放全部”；
  - 当前播放行会用绿色背景和“播放中”标签标记。
- **右侧详情面板**：
  - “歌词”和“队列”改为标签切换，不再上下挤在一起；
  - 可通过面板右上角 `×`、工作区“收起详情”或播放栏按钮收起；
  - 收起后中央内容区自动扩展，播放栏仍保留“歌词/队列”快捷入口。
- **底部播放栏**：
  - 左侧显示封面、歌曲、歌手与当前音质/试听状态；
  - 中间保留上一首、播放/暂停、下一首和进度；
  - 右侧提供静音、音量滑块、`−/+`、百分比和歌词/队列面板开关。

## 图标与 Debian 打包

应用图标源文件位于：

```text
assets/icons/qqmusic-rs.svg
```

已生成 `16/24/32/48/64/128/256/512/1024` 多尺寸 PNG；运行时窗口使用 128px PNG 作为 X11 图标，并在 Wayland 下设置 `app_id=qqmusic-rs`，与 `.desktop` 文件匹配。

生成 `.deb`：

```bash
./packaging/build-deb.sh
```

脚本会：

- 使用 `cargo build --release --locked` 构建 release 二进制；
- 校验 `qqmusic-rs.desktop`；
- 安装二进制、桌面入口、AppStream 元数据、多尺寸 hicolor 图标和文档；
- 通过 `dpkg-shlibdeps` 自动计算共享库依赖；
- 在 `dist/` 生成类似 `qqmusic-rs_0.1.0_amd64.deb` 的安装包。

安装：

```bash
sudo apt install ./dist/qqmusic-rs_0.1.0_amd64.deb
```

也可以使用 `dpkg`：

```bash
sudo dpkg -i ./dist/qqmusic-rs_0.1.0_amd64.deb
sudo apt-get -f install
```

托盘依赖 Ubuntu 的 AppIndicator 扩展。当前环境已启用 `ubuntu-appindicators@ubuntu.com`；旧版 Ubuntu 如未启用可执行：

```bash
gnome-extensions enable ubuntu-appindicators@ubuntu.com
```

如需登录桌面后自动在托盘启动，可复制示例文件：

```bash
mkdir -p ~/.config/autostart
cp packaging/qqmusic-rs-autostart.desktop ~/.config/autostart/qqmusic-rs.desktop
```

安装 `.deb` 后也可以使用：

```bash
cp /usr/share/doc/qqmusic-rs/examples/qqmusic-rs-autostart.desktop \
   ~/.config/autostart/qqmusic-rs.desktop
```

说明：`.deb` 为当前构建主机架构和 glibc 构建。本项目在当前 Ubuntu 26.04 / amd64 环境生成；如需兼容 Ubuntu 22.04/24.04 等旧发行版，应在对应发行版容器中重新运行打包脚本。可通过 `DEB_OUTPUT_DIR` 和 `DEB_MAINTAINER` 环境变量覆盖输出目录与维护者信息。

## 架构

```text
src/
├── main.rs                仅调用 bootstrap::run
├── lib.rs                 crate 入口与 desktop feature 边界
├── bootstrap.rs           GPUI 初始化、窗口创建、smoke test
├── app_services.rs        进程级服务容器：runtime、client、会话存储与续期服务
├── session_supervisor.rs  独立后台会话监督：定时检查、自动续期与失败退避
├── tray.rs                Linux 托盘服务
├── single_instance.rs     Unix Socket 单实例锁与窗口唤醒
├── audio.rs               独立音频线程与 AudioCommand/AudioEvent
├── lyrics.rs              LRC 解析、翻译对齐、当前行计算
├── session.rs             Session、AccountProfile、0600 权限持久化
├── ui/
│   ├── mod.rs             应用状态与 Render 根布局
│   ├── controller.rs      后台任务与状态机
│   ├── events.rs          AppEvent 与界面状态类型
│   ├── theme.rs           调色板、字体与图标路径
│   ├── titlebar.rs        自绘标题栏
│   ├── sidebar.rs         导航、快捷面板、最近播放
│   ├── workspace.rs       搜索页与音乐库页
│   ├── components.rs      封面和歌曲行组件
│   ├── right_panel.rs     歌词/队列标签面板
│   ├── player.rs          播放栏与音量控制
│   └── login.rs           微信扫码登录浮层
└── qqmusic/
    ├── mod.rs
    ├── models.rs          领域模型
    ├── error.rs           分层错误
    ├── transport.rs       URL、hash33、协议常量
    ├── parsing.rs         纯响应解析
    ├── client.rs          会话、comm、CGI 调用核心
    ├── auth.rs            微信登录与续期
    ├── catalog.rs         搜索、详情、歌词、封面缓存
    ├── playback.rs        VKey 与音频下载缓存
    └── library.rs         用户信息与歌单
```

核心库和桌面 UI 通过 Cargo feature 隔离：

```bash
cargo check --no-default-features --lib   # 不编译 GPUI，只验证核心库
```

单实例通过 Unix Socket 实现：

```text
$XDG_RUNTIME_DIR/qqmusic-rs/instance.sock
```

- 第一个进程绑定并监听 Socket；
- 后续启动发送 `SHOW` 后立即退出；
- 已有实例收到命令后激活或重新创建主窗口；
- 异常退出遗留的 Socket 会在下次启动时自动清理。

更详细的边界、依赖规则和“新增功能怎么落模块”的说明见 [docs/architecture.md](docs/architecture.md)。

### 运行线程模型

```text
GPUI 主线程
  ├─ Entity<QqMusicApp>：只保存 UI 状态
  ├─ async_channel：接收后台事件并更新 Entity
  ├─ AppServices（进程级，跨窗口存活）
  ├─ Tokio worker：会话续期、网络、搜索、二维码轮询、歌曲/封面下载
  └─ Audio worker：Rodio/cpal，独占音频输出与解码器

QQ Music RPC ←→ qqmusic::MusicClient ←→ Tokio worker
                                              │
                                              ▼
                                      AppEvent → GPUI Entity
                                              │
                                              ▼
                                      AudioCommand → Audio worker
```

GPUI 界面不会直接执行阻塞网络或音频操作，也不拥有自动续期循环。`SessionSupervisor` 在后台更新 `MusicClient` 与 `SessionStore`，再通过 `SessionEvent → AppEvent` 通知界面；所有登录、搜索、下载、歌词和播放器状态都通过消息回流到 `QqMusicApp::handle_event`。

## 构建与运行

环境要求：

- Rust 稳定版（项目在 Rust 1.100 上验证）
- Linux 构建音频需要 ALSA 开发库
- Linux 桌面建议有 Noto Sans CJK SC 或 WenQuanYi 中文字体
- 需要可用的音频输出设备；没有设备时应用仍可启动，播放栏会提示音频不可用

```bash
cargo build
cargo run
```

启动后会自动搜索“周杰伦”，点击任意歌曲即可尝试播放。

### 调试入口

```bash
# 不启动窗口，验证真实网络搜索、歌词、音源与缓存
cargo run -- --smoke-test

# 启动后立即打开微信扫码登录浮层，便于调试验证
cargo run -- --open-login

# 只执行一次会话续期并保存结果（不输出 token）
cargo run -- --refresh-session

# 启动后不创建主窗口，只驻留右上角托盘
cargo run -- --hidden

# 输出二维码状态码（只记录状态码，不记录 uuid/code/token）
RUST_LOG=qqmusic_rs=debug cargo run -- --open-login
```

## 使用的 QQ 音乐协议

统一 CGI 网关：

```text
POST https://u.y.qq.com/cgi-bin/musicu.fcg
{ "comm": { ... }, "req_0": { "module": "...", "method": "...", "param": { ... } } }
```

主要调用：

| 能力 | module / method |
|---|---|
| 桌面搜索 | `music.search.SearchCgiService.DoSearchForQQMusicDesktop` |
| Web 搜索回退 | `GET https://c.y.qq.com/soso/fcgi-bin/search_cp` |
| 歌曲详情 | `music.pf_song_detail_svr.get_song_detail_yqq` |
| 登录音源 | `music.vkey.GetVkey.UrlGetVkey` |
| 匿名/试听音源 | `vkey.GetVkeyServer.CgiGetVkey` |
| 歌词 | `https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg` |
| 用户信息 | `music.UserInfo.userInfoServer.GetLoginUserInfo` |
| 用户歌单 | `music.musicasset.PlaylistBaseRead.GetPlaylistByUin` |
| 歌单曲目 | `music.srfDissInfo.DissInfo.CgiGetDiss` |
| 微信换票 | `music.login.LoginServer.Login` |

微信登录流程：

```text
GET open.weixin.qq.com/connect/qrconnect
  → 解析 uuid
GET open.weixin.qq.com/connect/qrcode/{uuid}
  → 显示二维码图片
GET lp.open.weixin.qq.com/connect/l/qrconnect?uuid=...&last=404
  → 408 等待；404 已扫码；405 授权成功；402/500 过期；403 取消
POST musicu.fcg，music.login.LoginServer/Login
  → musicid / musickey / refresh_token / refresh_key
```

微信账号的 `musicid` 始终按字符串处理，避免超过 JavaScript/JSON 安全整数后发生精度丢失。

## 本地数据

- 会话：`~/.config/qqmusic-rs/session.json`
  - Unix 下权限设置为 `0600`
  - 当前原型使用受限权限文件保存，不记录 Cookie/Token 日志
  - 后续可替换为 Keychain、Credential Manager 或 Secret Service
- 缓存：`~/.cache/qqmusic-rs/`
  - `covers/`：封面图
  - `audio/`：已下载音频
  - `qr/`：临时二维码图片

## 已知限制

- 这是原型，不是腾讯授权客户端；接口、字段和风控策略随时可能变化。
- 未实现验证码绕过、设备指纹伪造、VIP/无损权益绕过。
- 登录音源优先使用 Web 侧会话字段；若账号风险控制要求额外设备校验，需要重新验证对应线路。
- 歌词目前支持普通 LRC/翻译；逐字 QRC 的受保护格式未做处理。
- 暂无播放进度拖动、系统媒体键、托盘、本地曲库、播放列表编辑和自动更新。
- 桌面封面采用本地缓存；首次看到某张封面时会先显示占位图，下载完成后自动刷新。

## 下一步建议

1. 把会话存储迁移到系统钥匙串，并给敏感字段加 `secrecy`/`zeroize`。
2. 将封面和音频缓存增加容量上限与 LRU 清理。
3. 给播放栏增加可拖动 Slider、音量控制和媒体键。
4. 以 `MusicProvider` trait 封装协议层，为接口迁移和测试 fixture 留出替换点。
5. 为搜索、歌单、扫码状态机和会话续期补充脱敏后的录制响应测试。
