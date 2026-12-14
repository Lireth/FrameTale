# 帧语 FrameTale

> EVERY FRAME TELLS A STORY.
>
> Modern Desktop Video Editor · 面向普通用户与个人创作者的轻量级桌面视频编辑器

FrameTale 是一款原生 Windows 桌面视频剪辑软件，使用 **Rust + GPUI** 构建，全程 GPU 渲染，不使用 Electron、WebView 或任何网页技术实现界面。

`v1.0.0` · `Windows 10/11 x64` · `Rust 1.90+` · `GPUI 0.3.0` · `MIT`

**交付文档**：[功能清单](docs/软件功能清单.md) · [工程架构](docs/工程架构说明.md) · [性能与测试报告](docs/测试报告.md) · [已知问题](docs/已知问题清单.md) · [用户使用说明](docs/用户使用说明.md)

---

## 目录

- [项目状态](#项目状态)
- [功能](#功能)
- [技术栈](#技术栈)
- [环境要求](#环境要求)
- [快速开始](#快速开始)
- [常用开发命令](#常用开发命令)
- [目录结构](#目录结构)
- [快捷键](#快捷键)
- [项目文件](#项目文件)
- [设计约定](#设计约定)
- [验证状态](#验证状态)
- [常见问题](#常见问题)
- [参与开发](#参与开发)
- [许可](#许可)

---

## 项目状态

**v1.0.0 正式发布版**：导入 → 多片段 / 多轨编辑 → 实时预览 → 保存 / 重开 → 导出 MP4 → 结果校验 的完整闭环，
已通过真实媒体验收、GUI 全流程验收与安装/卸载验收（详见 [测试报告](docs/测试报告.md)）。

- 预览与导出共用 `engine/render_plan.rs` 的时间线语义（片段位置、入点、出点、层级与音频规则），不存在两套换算。
- 每个命令在 `core/commands.rs` 中登记真实可用性（可用 / 禁用并附原因 / 未实现并附原因），界面不会把未实现能力显示为成功。
- 文件读写、媒体探测、导出与校验都是真实实现，失败时返回错误并如实提示。
- 可靠性：原子保存 + `.bak` 备份 + 项目结构体检 + 自动保存 + 崩溃恢复 + 未保存退出确认。
- 尚未接入的音频播放、多轨合成预览与画面变换已在界面与文档中明确标注。

## 功能

### 已实现

| 区域 | 能力 |
| --- | --- |
| 窗口 | Windows 原生窗口、自绘标题栏（最小化 / 最大化 / 关闭）、最小尺寸 1120×720 |
| 菜单栏 | 文件 / 编辑 / 项目 / 时间线 / 视图 / 帮助，下拉菜单、快捷键提示、禁用原因、未实现标记 |
| 工具栏 | 撤销、重做、保存、导出视频入口（打开导出面板） |
| 媒体库 | 全部 / 视频 / 音频 / 图片分类（带计数）、搜索（支持中文输入法）、系统文件对话框导入、ffprobe 元数据探测、素材选中 |
| 预览区 | 16:9 画布、当前时间码 / 总时长、播放 / 暂停、上一帧 / 下一帧、真实硬件解码帧、播放头推进与自动停止 |
| 属性面板 | 素材 / 视频 / 音频信息、片段位置与源区间、音量调整、音视频分离按钮、轨道状态 |
| 时间线 | 动态刻度、V2 叠加 / V1 主视频 / A1 音频三条轨道、片段渲染与选中、拖动移动、左右边界裁剪、分割、轨道静音 / 锁定 / 隐藏、缩放与滚动、删除片段 |
| 剪辑操作 | 视频裁剪、分割、多片段拼接（首尾相接）、多轨视频叠加、多轨音频混合、音量调整、音视频分离、复制 / 粘贴 / 复制一份、时间线自动排序 |
| 导出 | FFmpeg MP4（H.264 + AAC）、720p / 1080p / 4K、24 / 25 / 30 / 50 / 60 fps、视频码率选择、输出路径选择、覆盖保护 |
| 硬件编码 | 真实编码检测 NVIDIA NVENC / AMD AMF / Intel QSV，优先硬件，初始化失败自动回退 libx264 |
| 导出任务 | 实时进度、已处理时长、速度与帧数、任务阶段、取消、错误提示、临时文件清理 |
| 结果校验 | FFprobe 检查文件存在、视频流、音频流、音频参数、分辨率、帧率与时长，逐项展示通过 / 未通过 |
| 状态栏 | 项目保存状态（含保存中 / 打开中 / 自动保存时间）、缩略图缓存、ffprobe 状态、解码方式与帧缓存、导出进度、缺失素材、播放头、运行时长、版本、画幅 |
| 项目 | 新建、打开（后台读取）、保存 / 另存为（后台写 + 原子替换）、示例项目、撤销 / 重做（64 步 + 48MB 预算） |
| 可靠性 | 自动保存（独立目录）、崩溃恢复面板、`.bak` 回退、项目结构体检修复、未保存退出确认、素材缺失提示 |
| 快捷键 | Ctrl+N/O/S/Shift+S/I/E、Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y、Ctrl+C/V/D/B、Ctrl+Shift+N 吸附、Ctrl+F、空格、方向键、Delete、Ctrl+=/-/0、Esc |
| 发布 | 内嵌图标与版本信息、单文件安装程序、免安装 ZIP、按用户安装 / 卸载、`.frametale` 文件关联 |

### 尚未实现（界面中已明确标注）

- 音频播放与音画同步
- 多轨 GPU 合成预览（预览显示最上层可见画面，导出会完整合成所有轨道）
- 片段画面变换与关键帧、转场、字幕
- 代理媒体与后台导出队列
- 导出码率控制策略（CBR / VBR / 双遍）

后续计划见 [DEVELOPMENT.md](DEVELOPMENT.md) 第 15 节「下一步计划」。

## 技术栈

| 类别 | 选型 |
| --- | --- |
| 语言 | Rust Stable（edition 2021） |
| UI | GPUI 0.3.0 + gpui_platform 0.3.0（Zed 的 GPU 加速 UI 框架） |
| 异步运行时 | Tokio |
| 序列化 | Serde / Serde JSON |
| ID | UUID v4 |
| 日志 | tracing / tracing-subscriber |
| 媒体元数据 / 校验 | FFprobe（外部可执行文件） |
| 视频编码 / 导出 | FFmpeg（外部可执行文件，H.264 + AAC） |
| 文件对话框 | rfd（原生 Windows 对话框） |

## 环境要求

- Windows 10 / 11 x64
- Rust Stable **1.90+**（`Cargo.toml` 中 `rust-version = "1.90"`；已验证 `rustc 1.100.1`）
- MSVC 构建工具 + Windows SDK（已验证 VS Build Tools 18 + Windows SDK 10.0.26100）
- 可选：`ffprobe.exe` 与 `ffmpeg.exe`，查找顺序为 `FRAMETALE_FFPROBE` / `FRAMETALE_FFMPEG` 环境变量 → 程序目录 → `程序目录/tools/` → 当前目录 → `当前目录/tools/` → `PATH`
  - 没有 ffprobe：素材元数据与导出校验不可用，界面会如实标注
  - 没有 ffmpeg：缩略图、预览解码与视频导出不可用，界面会如实标注

## 快速开始

```powershell
# 开发运行
cargo run

# 载入示例项目（素材为示例占位数据，便于查看界面）
cargo run -- --sample

# 发布构建，产物：target\release\FrameTale.exe
cargo build --release

# 打包：免安装 ZIP + 单文件安装程序
powershell -ExecutionPolicy Bypass -File installer\build-package.ps1
```

安装包产物（`target\package\`）：

- `FrameTaleSetup-1.0.0.exe`：单文件安装程序（按用户安装，无需管理员权限）
- `FrameTale-1.0.0-win64.zip`：免安装压缩包（解压后双击 `install.cmd`）

端到端自检（在真实应用进程里跑完整流程并输出 JSON 报告）：

```powershell
target\release\FrameTale.exe --self-test D:\out\report.json `
    --self-test-media D:\素材 --self-test-export D:\out\test.mp4
```

依赖下载较慢时，仓库内已提供可选镜像配置 `.cargo/config.toml`（只替换下载地址，不改变 `Cargo.lock` 的包身份与校验和）；网络正常时可以直接删除该文件。首次构建需要编译 GPUI 及其全部依赖。

日志级别通过 `RUST_LOG` 控制：

```powershell
$env:RUST_LOG = "frametale=debug"
cargo run
```

## 常用开发命令

| 命令 | 说明 |
| --- | --- |
| `cargo check --all-targets` | 类型检查 |
| `cargo build` | 调试构建 |
| `cargo run` | 运行 |
| `cargo test` | 单元测试（133 项） |
| `cargo clippy --all-targets` | 静态检查 |
| `cargo fmt` | 格式化 |

## 目录结构

```
src/
├── main.rs              入口：日志（控制台 + 文件）、启动窗口
├── app.rs               应用引导：主题、快捷键、主窗口、退出清理
├── core/                主题系统、图标、命令管理、全局状态、撤销历史
├── project/             项目模型、持久化、损坏修复、最近打开
├── timeline/            时间线模型与渲染（含视口裁剪）
├── media/               媒体模型与媒体库面板
├── engine/              FFprobe 探测、预览解码、渲染计划、导出管线与校验
├── services/            项目 / 媒体 / 时间线 / 导出 / 自动保存业务流程
├── ui/                  工作台、导航、预览、属性、状态栏、浮层、通用控件、端到端自检
└── utils/               时间码、格式化、时钟、路径、性能采样
assets/
├── icons/               内嵌线性图标（SVG 源码，编译期 include_bytes）
├── app.ico              应用图标（16–256px，多尺寸）
├── app.rc               Windows 版本信息与图标资源
└── UI/                  UI/UX 设计参考稿
installer/               安装 / 卸载脚本、自解压 stub、打包脚本、第三方许可说明
docs/                    功能清单、架构说明、测试报告、已知问题、用户使用说明
build.rs                 调用 rc.exe 把图标与版本信息写进 exe
```

依赖方向：`ui → services / engine / core`，`services → project / media / engine`，模型层不依赖 UI。分层规则、命令扩展方式与主题系统详见 [DEVELOPMENT.md](DEVELOPMENT.md)。

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| Ctrl + N | 新建项目 |
| Ctrl + O | 打开项目 |
| Ctrl + S | 保存项目 |
| Ctrl + I | 导入素材 |
| Ctrl + E | 打开导出视频面板 |
| Ctrl + Z | 撤销 |
| Ctrl + Shift + Z / Ctrl + Y | 重做 |
| Ctrl + F | 聚焦搜索框 |
| Space | 播放 / 暂停 |
| ← / → | 上一帧 / 下一帧 |
| Delete | 删除选中片段 |
| Ctrl + = / Ctrl + - / Ctrl + 0 | 时间线放大 / 缩小 / 重置 |
| Esc | 关闭菜单 / 模态 / 提示 |

## 项目文件

- 扩展名 `.frametale`，内容为 JSON 文档，包含 `schema_version`、项目参数、媒体库、时间线与播放头位置。
- 默认保存目录为 `文档/FrameTale`，未命名项目默认保存为 `未命名项目.frametale`。
- 保存采用「先写 `.frametale.tmp` 再原子替换」，写入中断不会损坏已有项目文件。
- 打开时校验版本：`schema_version` 高于当前支持版本（1）时拒绝加载。
- 项目文件只记录素材路径与元数据，不打包媒体数据。

## 设计约定

1. **单一样式来源**：所有颜色、尺寸、字体来自 `core/theme.rs`，面板与控件不内联硬编码色值。
2. **状态单向流动**：`core/state.rs::AppState` 是唯一数据源，面板只读，修改统一经过命令层。
3. **不伪造成功**：未实现功能只给出「未实现」提示，不产生虚假的成功反馈。
4. **可撤销的修改**：改动项目数据的操作先调用 `AppState::begin_change()` 记录快照。

新增命令、面板或图标的完整步骤见 [DEVELOPMENT.md](DEVELOPMENT.md)。

## 验证状态

完整数据、截图与失败记录见 [docs/测试报告.md](docs/测试报告.md)。

| 项目 | 结果 |
| --- | --- |
| `cargo check --all-targets` | 通过（0 警告） |
| `cargo test` | 133 项全部通过 |
| 真实媒体验收 | 11 个文件导入、缩略图 8 张、项目落盘重开一致 |
| 真实解码验收 | 1920×1080 · NVDEC 硬解 · 连续三帧只启动一次会话 |
| 真实导出验收 | NVENC · 1080p30 · FFprobe 八项校验全部通过 |
| 应用内端到端自检 | 12/12 通过（源码构建与安装版各一次） |
| GUI 全流程 | 启动 → 新建 → 导入 → 加时间线 → 移动 → 分割 → 预览 → 保存 → 关闭 → 重开 → 导出，截图取证 |
| 导出结果外部核验 | ffprobe 参数一致、全量解码无错误、抽帧时间码与时间线一致 |
| 稳定性 | 自动保存、崩溃恢复、素材缺失、项目损坏回退、导出取消、最小窗口 均实测 |
| 性能 | 1000 片段渲染平均 0.53ms/帧；10000 片段 0.70ms/帧（视口裁剪） |
| 安装 / 卸载 | 文件、快捷方式、HKCU 卸载项、文件关联 均验证 |

运行环境：Windows 11（26100，150% 缩放），rustc 1.100.1，MSVC Build Tools 18，Windows SDK 10.0.26100，FFmpeg 9.1。

真实媒体/导出/取消验收可通过环境变量复现（见 [DEVELOPMENT.md](DEVELOPMENT.md) 第 13 节）：

```powershell
$env:FRAMETALE_ACCEPTANCE_MEDIA = "D:\素材"
$env:FRAMETALE_DECODE_FIXTURE   = "D:\素材\片段.mp4"
$env:FRAMETALE_EXPORT_FIXTURE   = "D:\素材"
$env:FRAMETALE_CANCEL_FIXTURE   = "D:\素材\片段.mp4"
cargo test --release -- --nocapture
```

## 常见问题

**状态栏显示「未检测到 ffprobe」怎么办？**

将 `ffprobe.exe` 放入 `PATH`、程序目录或 `程序目录/tools/`，或用 `FRAMETALE_FFPROBE` 指定完整路径后重启。未检测到时素材仍可导入，只是元数据留空并在素材备注中记录真实原因。

**为什么导出按钮是灰的？**

时间线为空、未检测到 ffmpeg，或已有导出任务正在运行时会禁用导出并在菜单中给出原因。示例项目使用的是占位素材，没有本地文件，无法真正导出，面板会明确列出原因。

**为什么预览画面没有声音？**

当前版本尚未接入音频播放，导出文件包含完整混音。预览只显示最上层可见画面，导出会合成全部轨道。

**可以手动修改 `.frametale` 文件吗？**

它是可读的 JSON，但字段受 `schema_version` 约束，手工修改可能被拒绝加载，建议通过应用操作。

**支持其他操作系统吗？**

当前仅支持 Windows x64（GPUI Windows 后端，D3D11 渲染），其他平台未验证。

**构建慢或依赖下载失败？**

首次构建需要编译 GPUI 及其全部依赖；下载慢时保留 `.cargo/config.toml` 的镜像配置即可。

## 参与开发

- 修改前阅读 [DEVELOPMENT.md](DEVELOPMENT.md) 的分层结构与命令约定。
- 提交前执行 `cargo fmt`、`cargo clippy --all-targets`、`cargo test`。

## 许可

本项目采用 [MIT](LICENSE) 许可。
