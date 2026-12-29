# QQ Music RS

一个使用 Rust 和 [GPUI Kit](https://crates.io/crates/gpui-kit) 实现的 QQ 音乐桌面客户端原型，面向 Ubuntu/Linux 桌面，提供搜索、播放、歌词、歌单、微信扫码登录、托盘驻留和 Debian 打包。

> 仅用于个人学习和技术研究。项目不提供音乐内容或账号权益授权，不绕过 VIP、付费音质、地区限制或 DRM。公开分发前请自行确认腾讯平台规则、商标、版权和接口授权。

## 功能

- GPUI 三栏界面、自绘标题栏、播放栏和微信扫码登录浮层。
- 桌面搜索 RPC 与公开 Web 搜索回退。
- 歌曲详情与音源解析、队列播放、暂停/继续、上一首/下一首、顺序播放/随机播放/单曲循环、可点击和拖动的播放进度。
- 静音、音量滑块、`−/+` 调节和当前音量百分比。
- 普通 LRC/翻译歌词解析、当前行高亮与自动居中，点击歌词行可跳转播放位置。
- 微信扫码登录、会话持久化和后台自动续期；关闭窗口后仍可继续续期。
- 登录后加载账号信息和歌单，查看歌单曲目并播放。
- 关闭到托盘、托盘播放控制、真正的托盘退出和单实例唤醒。
- 记住主窗口普通状态尺寸，重新打开时居中显示。
- 提供 SVG 和多尺寸 PNG 图标，以及 Debian `.deb` 打包。

## 快速开始

环境要求：

- 当前稳定版 Rust（项目在 Rust 1.100 上验证）；
- Linux 音频构建需要的 ALSA 开发库；
- 可用的音频输出设备；没有设备时应用仍可启动，但播放栏会提示音频不可用；
- Ubuntu 托盘需要 StatusNotifierItem/AppIndicator 支持；
- 中文字体建议安装 Noto Sans CJK SC 或 WenQuanYi Micro Hei。

```bash
cargo run
```

启动后默认进入搜索页并自动搜索“周杰伦”。点击任意歌曲即可尝试播放；登录后可使用账号歌单，并优先尝试高品音质。

## 使用说明

- **微信登录**：点击账号区域的登录入口，用微信扫描二维码并在手机上确认。登录成功后会话保存到配置目录，下次启动自动恢复。
- **后台续期**：应用驻留托盘时由后台服务每 5 分钟检查会话，在到期前 1 小时自动续期；续期失败会按 30 分钟退避重试。
- **托盘与退出**：关闭主窗口只隐藏到托盘；只有托盘菜单的“退出 QQ Music RS”才结束进程。托盘菜单为纯文字项。
- **单实例**：应用运行时再次启动 `qqmusic-rs` 会唤醒已有实例的窗口；退出过程中立即重新启动会等待旧实例释放 Socket 后正常打开新实例。
- **播放进度**：点击或拖动底部进度条可跳转播放位置；点击任意歌词行会跳到该行时间戳。
- **播放模式**：播放栏按钮在顺序播放、随机播放和单曲循环之间切换；上次选择会保存到 `playback.json`，重启后恢复。
- **窗口尺寸**：应用记住上次普通状态下的窗口尺寸；最大化/全屏不会覆盖该尺寸，窗口位置不持久化。
- **本地数据**：
  - 配置：`$XDG_CONFIG_HOME/qqmusic-rs/`（默认 `~/.config/qqmusic-rs/`），包含 `session.json`、`window.json` 和 `playback.json`；
  - 缓存：`$XDG_CACHE_HOME/qqmusic-rs/`（默认 `~/.cache/qqmusic-rs/`），包含封面、音频和临时二维码；
  - `session.json` 含登录凭证，Unix 下使用 `0600` 权限，请不要分享或提交该文件。

## 命令行

| 参数 | 用途 |
| --- | --- |
| `--hidden` | 不创建主窗口，直接驻留托盘，适合开机自启动 |
| `--open-login` | 启动后立即打开微信扫码登录浮层 |
| `--smoke-test` | 不创建窗口，验证真实网络搜索、歌词和音源链路 |
| `--refresh-session` | 单独诊断保存的会话续期；请不要与正在运行的实例并行执行 |

调试日志使用 `RUST_LOG=qqmusic_rs=debug cargo run -- --open-login`。日志不会输出二维码 uuid、code 或会话 token。

## 构建与打包

```bash
# Debug 构建并运行
cargo build
cargo run

# 生成 Debian 安装包
./packaging/build-deb.sh

# 安装生成的包
sudo apt install ./dist/qqmusic-rs_0.1.0_amd64.deb
```

`.deb` 会安装二进制、桌面入口、AppStream 元数据、多尺寸图标和文档。打包脚本会自动计算共享库依赖；当前包按构建主机架构和 glibc 构建，其他 Ubuntu 版本建议在对应发行版环境重新打包。

如需登录桌面后自动驻留托盘，可复制开机自启动示例：

```bash
mkdir -p ~/.config/autostart
cp /usr/share/doc/qqmusic-rs/examples/qqmusic-rs-autostart.desktop \
   ~/.config/autostart/qqmusic-rs.desktop
```

## 开发与文档

常用验证命令：

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo check --no-default-features --lib
```

- [需求文档](docs/requirements.md)：产品范围、业务规则和验收标准。
- [设计文档](docs/design.md)：模块边界、关键流程、并发不变量和设计取舍。
- [AGENTS.md](AGENTS.md)：编码 agent 的项目结构、质量门槛和修改规范。

## 已知限制

- 这是原型，不是腾讯授权客户端；上游接口、字段和风控策略可能变化。
- 不实现验证码绕过、设备指纹伪造、VIP/无损权益绕过或受保护 QRC 歌词解密。
- 当前歌词支持普通 LRC/翻译；暂不支持逐字 QRC。
- 暂无系统媒体键、本地曲库、歌单编辑和自动更新。
- 会话目前使用受限权限文件保存，尚未迁移到系统钥匙串；缓存尚未实现容量上限和 LRU 清理。
- 当前仅提供 Linux/Ubuntu 桌面打包；Windows/macOS 安装包不在当前范围内。
