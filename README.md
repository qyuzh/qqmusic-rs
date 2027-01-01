# QQ Music RS

一个使用 Rust 和 [GPUI Kit](https://crates.io/crates/gpui-kit) 实现的 QQ 音乐桌面客户端原型，面向 Ubuntu/Linux 桌面。启动后默认进入“我的音乐”，支持搜索播放、歌单与每日推荐、歌词、本地缓存、托盘驻留和 Debian 打包。

> 仅用于个人学习和技术研究。项目不提供音乐内容或账号权益授权，不绕过 VIP、付费音质、地区限制或 DRM。公开分发前请自行确认腾讯平台规则、商标、版权和接口授权。

![QQ Music RS 主界面：每日推荐、播放栏、歌词与播放队列](demo.png)

## 主要功能

- 搜索歌曲、歌手和专辑；查看歌手/专辑全部歌曲、账号歌单与每日推荐 30 首。
- 队列播放、顺序/随机/单曲循环、进度拖动、普通 LRC/翻译歌词及当前行居中高亮。
- 微信扫码登录、会话持久化、后台自动续期和退出登录。
- 本地音频缓存、固定保留、容量上限、LRU 清理与断网离线回退。
- 恢复上次播放曲目、队列、音量、播放模式、播放进度和窗口尺寸。
- 托盘驻留与播放控制、单实例唤醒，以及多尺寸图标和 `.deb` 打包。

完整业务规则、状态语义和验收标准见 [需求文档](docs/requirements.md)；模块边界和实现取舍见 [设计文档](docs/design.md)。

## 快速开始

环境要求：

- 当前稳定版 Rust（项目在 Rust 1.100 上验证）和 ALSA 开发库；
- 可用的音频输出设备；没有设备时应用仍可启动并提示音频不可用；
- Ubuntu 托盘需要 StatusNotifierItem/AppIndicator 支持；中文字体建议安装 Noto Sans CJK SC 或 WenQuanYi Micro Hei。

```bash
cargo run
```

## 命令行

| 参数 | 用途 |
| --- | --- |
| `--hidden` | 不创建主窗口，直接驻留托盘，适合开机自启动 |
| `--open-login` | 启动后立即打开微信扫码登录浮层 |
| `--smoke-test` | 不创建窗口，验证真实网络搜索、歌词和音源链路 |
| `--refresh-session` | 单独诊断保存的会话续期；请不要与正在运行的实例并行执行 |

调试日志使用 `RUST_LOG=qqmusic_rs=debug cargo run -- --open-login`。日志不会输出二维码 uuid、code 或会话 token。

Linux 下默认优先使用 Wayland；若 Wayland 窗口初始化失败且 X11 可用，应用会在同一进程内切换到 X11/XWayland 后重试。可用 `QQMUSIC_DISPLAY_BACKEND=wayland` 或 `QQMUSIC_DISPLAY_BACKEND=x11` 强制指定后端。

## 构建与安装

```bash
cargo run
./packaging/build-deb.sh
sudo apt install ./dist/qqmusic-rs_0.1.0_amd64.deb
```

`.deb` 会安装二进制、桌面入口、AppStream 元数据、多尺寸图标和文档。打包脚本会自动计算共享库依赖；当前包按构建主机架构和 glibc 构建，其他 Ubuntu 版本建议在对应发行版环境重新打包。

如需登录桌面后自动驻留托盘，可复制开机自启动示例：

```bash
mkdir -p ~/.config/autostart
cp /usr/share/doc/qqmusic-rs/examples/qqmusic-rs-autostart.desktop \
   ~/.config/autostart/qqmusic-rs.desktop
```

## 本地数据

- 配置：`$XDG_CONFIG_HOME/qqmusic-rs/`（默认 `~/.config/qqmusic-rs/`），保存会话、窗口尺寸、播放状态、播放/搜索历史和缓存索引。
- 缓存：`$XDG_CACHE_HOME/qqmusic-rs/`（默认 `~/.cache/qqmusic-rs/`），保存封面、`audio/` 音频和临时二维码。
- `session.json` 含登录凭证，Unix 下使用 `0600` 权限，请不要分享或提交该文件。

## 开发与文档

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo check --no-default-features --lib
```

- [需求文档](docs/requirements.md)：产品范围、业务规则和验收标准。
- [设计文档](docs/design.md)：模块边界、关键流程、并发不变量和设计取舍。
- [AGENTS.md](AGENTS.md)：编码 agent 的项目结构、质量门槛和修改规范。

## License

本项目采用 [MIT License](LICENSE)。

## 已知限制

- 这是原型，不是腾讯授权客户端；上游接口、字段和风控策略可能变化。
- 歌词仅支持普通 LRC/翻译，暂不支持逐字 QRC；暂无系统媒体键、本地曲库、歌单编辑和自动更新。
- 当前仅提供 Linux/Ubuntu 打包；会话尚未迁移到系统钥匙串，封面缓存尚无容量上限。
