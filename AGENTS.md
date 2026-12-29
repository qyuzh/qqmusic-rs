# AGENTS.md

本文件面向在本仓库中工作的编码 agent。只记录仓库特有、会影响决策的规则；用户文档和完整架构说明不在这里重复。

## 1. 项目概览与结构

- 项目类型：单 package、同时提供 library 与桌面 binary；默认启用 `desktop` feature。
- 主要入口：`src/main.rs` 保持极薄，只调用 `qqmusic_rs::bootstrap::run()`；核心能力从 `src/lib.rs` 导出。
- 桌面模块由 `#[cfg(feature = "desktop")]` 隔离：`bootstrap`、`single_instance`、`tray`、`ui`、`window_layout`。核心模块必须保持可在 `--no-default-features --lib` 下编译。
- 核心模块与职责：
  - `src/app_services.rs`：进程级服务容器，持有 Tokio runtime、`MusicClient`、`SessionStore`、`SessionSupervisor` 和会话事件通道；生命周期跨 GPUI 窗口。
  - `src/session_supervisor.rs`：后台会话监督服务，负责定时检查、自动续期、失败退避并发出 `SessionEvent`。
  - `src/session.rs`：`Session`、`AccountProfile`、`SessionStore` 与私有权限持久化。
  - `src/audio.rs`、`src/lyrics.rs`：独立音频线程/LRC 解析，不依赖 GPUI。
  - `src/qqmusic/`：QQ 音乐协议与领域能力。`client.rs` 负责 HTTP/comm/CGI 与会话，`auth.rs` 负责扫码和 refresh，`catalog.rs`、`playback.rs`、`library.rs` 按领域扩展 `MusicClient`；`transport.rs` 只放 URL/协议常量/签名工具，`parsing.rs` 只做响应规范化。
  - `src/ui/`：GPUI 页面、状态与事件处理。`mod.rs` 保存 `QqMusicApp` 状态和根布局，`controller.rs` 是后台任务与 UI 事件状态机，`events.rs` 定义 `AppEvent`/界面状态类型，其余文件只负责渲染对应区域。
  - `src/bootstrap.rs`、`src/tray.rs`、`src/single_instance.rs`：桌面启动、托盘和 Unix Socket 单实例生命周期。
  - `src/window_layout.rs`：主窗口普通尺寸的校验、带默认值的 JSON 持久化与恢复边界。
- 相关文档：
  - 用户文档：`README.md`
  - 需求文档：`docs/requirements.md`
  - 跨模块设计说明：`docs/design.md`
  - `docs/design.md` 是唯一的设计文档；不要另外建立平行架构文档，避免内容漂移。
  - 当前没有 CI 配置；不要凭空添加 CI 提供商或发布流水线。

## 2. 工具链与命令

- 使用当前稳定 Rust 工具链；`Cargo.toml` 使用 `edition = "2024"`，未固定 `rust-toolchain.toml` 或 `rust-version`，不要擅自添加版本约束。
- 清单检查：`cargo metadata --no-deps --format-version 1`
- 完整检查：`cargo check --all-targets`
- 仅核心库（修改核心模块、依赖或 feature 时运行）：`cargo check --no-default-features --lib`
- 格式检查：`cargo fmt --all --check`
- Clippy：`cargo clippy --all-targets -- -D warnings`
- 测试：`cargo test --all-targets`
- 公共 API 或文档示例变化时：`cargo test --doc`
- 真实网络链路验证（修改 QQ 音乐请求、解析或播放入口时，在网络可用时运行）：`cargo run -- --smoke-test`
- Debian 打包（修改桌面产物、资源、manifest 或发布相关内容时）：`./packaging/build-deb.sh`

说明：

- 本项目不是 workspace；不要给命令添加 `--workspace`，也不要盲目使用 `--all-features`。
- 工具链、打包工具或显示环境不可用时必须明确说明未验证，不得声称检查已通过。
- `--smoke-test` 会访问真实网络，不能替代单元测试；`--refresh-session` 和登录相关入口可能修改真实账户会话，除非任务需要，不要随手运行或打印其输出。
- `target/` 和 `dist/` 是忽略的构建产物；不要提交其中的文件。

## 3. 代码质量

### 格式、Lint 与错误

- 以 `rustfmt` 为准，不手工对抗格式化，不顺手格式化与任务无关的文件。
- 新代码不得引入 Clippy warning；不要用 crate 级 `#![allow(...)]` 掩盖问题，局部 `#[allow(...)]` 必须限制在最小作用域并说明原因。
- 生产代码中的网络、文件、环境变量和用户输入错误必须通过 `Result`/`?` 传播，并使用项目既有的 `QqMusicError` 或合适的上层错误类型；不要静默吞掉原因。
- `unwrap()`/`expect()` 只用于测试、静态资源解码、启动期不可恢复不变量等可证明场景，并写清原因。库代码不得因普通无效输入 panic。
- 禁止提交 `dbg!`、调试用 `println!`/`eprintln!`、注释掉的旧代码，以及可达生产路径中的 `todo!()`/`unimplemented!()`。
- 新增依赖必须有明确必要性；修改 `Cargo.toml` 或 `Cargo.lock` 时只做与当前任务相关的更新。`Cargo.lock` 由 Cargo 生成，不手工编辑。
- 默认禁止 `unsafe`。确需使用时必须隔离并封装安全 API；每个 `unsafe` 块都写 `// SAFETY:`，公共 `unsafe fn` 提供 `# Safety` 文档和边界测试。

### 会话与敏感信息

- `session.json` 包含 `musickey`、`refresh_token` 等敏感凭证。不得在日志、错误消息、测试夹具、提交内容或回复中输出完整 token、cookie、请求体或文件内容；调试时只报告字段是否存在、是否可刷新等非敏感信息。
- `SessionStore` 在 Unix 上必须以私有权限写入，并使用临时文件替换；不要绕开它直接写会话文件。
- 会话自动续期只能由 `SessionSupervisor` 负责。UI/controller 需要立即续期时调用 `refresh_now()` 并消费 `SessionEvent`，不要重新造第二个后台 refresh 循环。
- 并发修改会话时使用 `MusicClient::update_session` 或 `replace_session_if_matches` 等原子入口；不要读取旧快照后直接覆盖当前会话，否则迟到的 refresh 可能覆盖退出登录或新扫码结果。

### 异步与并发

- GPUI 主线程不得直接执行阻塞网络、磁盘或音频操作；通过 `AppServices.runtime` 启动网络任务，音频通过 `AudioHandle`/`AudioCommand` 交给独立音频线程。
- `AppServices` 由 bootstrap 在进程启动时创建一次，`QqMusicApp` 只持有 `Arc<AppServices>`。窗口关闭和重建只重建窗口绑定状态（如 InputState、Slider），不得重建 HTTP 客户端、runtime 或会话监督器。
- 后台任务通过 `async_channel` 发送 `AppEvent`/`SessionEvent`，由 `QqMusicApp::handle_event` 更新 UI；不要在渲染函数中发网络请求。
- 不要跨 `.await` 持有锁；`MusicClient` 内部使用同步 `RwLock` 保存会话，锁作用域必须保持短小。
- 窗口生命周期保持 `QuitMode::Explicit`：关闭主窗口只隐藏到托盘，只有托盘“退出 QQ Music RS”才停止音频和续期服务并退出进程。托盘菜单项保持纯文字，不添加 `icon_name`。
- 单实例行为依赖 `$XDG_RUNTIME_DIR/qqmusic-rs/instance.sock`；重复启动应发送 `SHOW` 唤醒已有实例后退出，不要创建第二个并行应用实例。

## 4. 测试

- 修复 bug 必须增加能在修复前失败的回归测试。
- 新行为至少有一个单元测试或集成测试；协议解析、响应规范化、会话持久化和会话比较替换优先在对应模块的 `#[cfg(test)]` 中覆盖。
- 跨模块、CLI 或公共 API 行为需要集成测试时再创建 `tests/`；当前没有空的 `tests/` 目录，不要为形式创建它。
- 测试验证行为和契约，不绑定无关内部实现；网络依赖用固定 fixture/本地输入替代，不把真实 QQ 请求作为单元测试前提。
- 不得通过删除测试、跳过测试或放宽断言让检查通过；确实无法覆盖时在交付说明中说明原因。
- `cargo run -- --smoke-test` 只作为真实网络冒烟验证；涉及托盘、窗口隐藏或单实例时可使用隔离的 `XDG_CONFIG_HOME`/`XDG_RUNTIME_DIR` 做启动验证，避免污染用户会话。

## 5. 文档与设计

### 文档分工

- `README.md` 面向使用者和项目介绍，说明运行方式、主要功能、常用命令和打包方式；详细协议与内部边界放在 `docs/design.md`。
- `docs/design.md` 记录跨模块边界、依赖方向、核心流程、不变量和关键取舍；修改 `AppServices`、会话监督、窗口/托盘生命周期或模块边界时同步更新它。
- `docs/requirements.md` 回答“为什么做、做什么、如何验收”，只写背景与目标、范围与非目标、业务规则、可验证验收标准和真正阻塞实现的未决问题。
- `docs/design.md` 回答边界、核心概念、关键流程、不变量、关键决策与取舍，以及必要的失败/边界处理。
- 小范围、局部且显而易见的改动不重复扩写需求或设计文档；只有行为、范围、边界或跨模块决策变化时才更新对应文件，不制造文档噪音。
- 文档保持简洁，先写结论和约束，再补背景；引用模块、类型和测试名称，不复制完整结构体定义、函数签名或逐行实现。
- 需求定义行为和验收，设计记录跨模块决策，代码和测试表达当前实现；发现不一致时在同一变更中修复代码或更新文档。

### 代码即设计

- 业务概念优先建模为明确类型和枚举，不在多个函数间反复传递含义不明的裸字符串、布尔值或通用 map。
- 网络响应先经过 `src/qqmusic/parsing.rs` 或对应边界规范化，不要让未校验的外部 JSON 直接成为 UI 领域状态。
- 通过模块、可见性和依赖方向表达边界；不要增加没有真实职责的转发层、无收益 trait 或 generics。
- 依赖方向保持：`ui` 只消费服务与领域 API，不直接拼装 QQ 音乐 JSON；`qqmusic` 不依赖 GPUI；`transport.rs` 不放领域模型，`parsing.rs` 不发网络请求。

## 6. 结构体、枚举与模块职责

- 新增或修改的公开结构体、领域结构体、跨模块传递结构体都必须有简短职责说明；公开枚举、trait 和外部协议边界类型也要说明其含义和边界。
- 说明优先回答：它代表什么概念、负责保证或执行什么、明确不负责什么；必要时补充关键不变量、所有权或生命周期。
- 不要写“歌曲结构体”“配置数据”这类只复述类型名的低信息量注释。字段注释只补充单位、格式、范围、空值语义或字段间不变量。
- 外部协议/model 类型与 UI 展示类型分开：网络 DTO 的校验、归一化应在协议层完成，UI 只使用规范化后的模型或明确标记的状态类型。
- 模块职责不直观时用 `//!` 说明其在系统中的位置和边界，尤其是 `app_services`、`session_supervisor`、设备/窗口生命周期模块。

## 7. 注释

- 注释解释“为什么”，不重复代码做了什么。优先记录业务原因、协议兼容原因、并发假设、锁/所有权不变量、安全边界和非显然的性能取舍。
- 公共 API 使用 `///` rustdoc；模块整体职责使用 `//!`；内部实现使用普通 `//`。需要时提供标准 `# Errors`、`# Panics`、`# Safety`、`# Examples` 章节。
- TODO 必须写明责任人或 issue、原因和移除条件；禁止匿名 TODO、注释掉的旧代码和与实现不一致的过时注释。
- 修改实现后同步更新或删除失效注释；历史由版本控制保留。

## 8. 修改边界

- 保持变更聚焦；除非任务明确要求，不要顺带重构、格式化无关文件或改变公共 API、CLI、配置格式和行为兼容性。
- 核心库与桌面层的 feature 边界不能破坏：`qqmusic/`、`audio.rs`、`lyrics.rs`、`session.rs`、`app_services.rs`、`session_supervisor.rs` 不依赖 GPUI 或桌面专用 crate。
- 新增 QQ 音乐接口时，把模型放在 `src/qqmusic/models.rs`，领域方法放在 `catalog.rs`/`playback.rs`/`library.rs`，网络统一走 `MusicClient`，URL/协议常量放在 `transport.rs`，解析优先放在 `parsing.rs`，再在 `src/ui/events.rs` 和 `controller.rs` 接入。
- 新增 UI 页面时，页面渲染逻辑放在 `src/ui/` 对应文件，通过 controller 事件和服务 API 获取数据，不在渲染代码中直接访问网络。
- 修改图标或 Debian 资源时保持 `assets/icons/qqmusic-rs.svg` 与 `assets/icons/png/` 各尺寸一致，并检查 `packaging/` 下的 desktop、metainfo 和脚本；不要提交 `dist/` 或 `target/`。
- 不提交密钥、凭证、会话文件、本地机器路径、临时文件或 IDE 产物；不要无故新增 CI、许可证或发布策略。

## 9. 完成前检查

- [ ] 变更范围符合任务要求，没有无关修改
- [ ] `cargo fmt --all --check` 通过
- [ ] `cargo clippy --all-targets -- -D warnings` 通过，或明确说明无法运行的原因
- [ ] `cargo test --all-targets` 通过
- [ ] 修改核心库或 feature 时，`cargo check --no-default-features --lib` 通过
- [ ] 修改公共文档/API 示例时，`cargo test --doc` 通过
- [ ] 修改桌面、托盘、窗口或打包内容时，完成对应启动/打包验证，并更新 `README.md`、`docs/requirements.md` 或 `docs/design.md`（如行为、范围或边界变化）
- [ ] 新增或修改的结构体职责、模块说明和注释准确
- [ ] 没有调试输出、废弃代码、占位符、敏感信息或未预期的生成文件
- [ ] 检查 `git diff` 和 `git status`，确认没有意外文件
