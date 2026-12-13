# 帧语 FrameTale

> EVERY FRAME TELLS A STORY.
>
> Modern Desktop Video Editor · 面向普通用户与个人创作者的轻量级桌面视频编辑器

FrameTale 是一款原生 Windows 桌面视频剪辑软件，使用 **Rust + GPUI** 构建，全程 GPU 渲染，不使用 Electron、WebView 或任何网页技术实现界面。

---

## 当前版本能力

本版本完成 **界面与基础架构**，并对每个功能标注真实状态：未实现的能力会以「未实现」标记或明确的提示浮层告知，不会伪造成功。

### 已实现

| 区域 | 能力 |
| --- | --- |
| 窗口 | Windows 原生窗口、自绘标题栏（最小化 / 最大化 / 关闭）、最小尺寸约束 |
| 菜单栏 | 文件 / 编辑 / 项目 / 时间线 / 视图 / 帮助，下拉菜单、快捷键提示、禁用原因、未实现标记 |
| 工具栏 | 撤销、重做、保存、导出视频入口（导出为未实现，点击给出明确提示） |
| 媒体库 | 全部 / 视频 / 音频 / 图片分类（带计数）、搜索（支持中文输入法）、系统文件对话框导入、ffprobe 元数据探测、素材选中 |
| 预览区 | 16:9 画布、当前时间码 / 总时长、播放 / 暂停、上一帧 / 下一帧、播放头推进与自动停止 |
| 属性面板 | 素材信息、视频信息、音频信息、文件状态；片段位置与源素材；轨道状态 |
| 时间线 | 动态刻度、V2 / V1 / A1 三条轨道、片段渲染与选中、轨道静音 / 锁定 / 隐藏、缩放按钮与滑杆、点击标尺定位播放头、删除片段 |
| 状态栏 | 项目保存状态、缓存状态、ffprobe 检测状态、播放头、运行时长、画幅 |
| 项目 | 新建、打开、保存、另存为（JSON + 临时文件原子替换）、示例项目、撤销 / 重做 |
| 快捷键 | Ctrl+N/O/S/I/E、Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y、Ctrl+F、空格、方向键、Delete、Ctrl+=/-/0、Esc |
| 辅助 | 关于、项目信息、快捷键一览、Toast 提示 |

### 未实现（界面中已明确标注）

- 视频解码与真实画面预览（画布仅显示占位信息和播放头所在片段名）
- 导出视频、编码管线
- 片段拖拽移动、裁剪、分割、吸附
- 添加 / 删除轨道
- 项目参数编辑（分辨率 / 帧率 / 采样率）
- 音频播放与音量控制
- 渲染缓存

---

## 技术栈

| 类别 | 选型 |
| --- | --- |
| 语言 | Rust Stable（edition 2021） |
| UI | GPUI 0.3.0 + gpui_platform 0.3.0（Zed 的 GPU 加速 UI 框架） |
| 异步运行时 | Tokio |
| 序列化 | Serde / Serde JSON |
| ID | UUID v4 |
| 日志 | tracing / tracing-subscriber |
| 媒体元数据 | FFprobe（外部可执行文件） |
| 文件对话框 | rfd（原生 Windows 对话框） |

---

## 环境要求

- Windows 10 / 11 x64
- Rust Stable（已用 `rustc 1.100.1` 验证）
- MSVC 构建工具 + Windows SDK（已用 VS Build Tools 18 + Windows SDK 10.0.26100 验证）
- 可选：`ffprobe.exe`（放在 `PATH`、程序目录或 `程序目录/tools/`，也可通过 `FRAMETALE_FFPROBE` 环境变量指定）

---

## 运行

```powershell
# 开发运行
cargo run

# 发布构建
cargo build --release
# 产物：target\release\frametale.exe
```

首次拉取依赖时，若访问 crates.io 较慢，仓库内已提供可选镜像配置 `.cargo/config.toml`（仅替换下载地址，不改变 Cargo.lock 的包身份与校验和）。网络正常时可以直接删除该文件。

带日志运行：

```powershell
$env:RUST_LOG = "frametale=debug"
cargo run
```

界面预览（直接载入示例项目，素材为示例占位数据）：

```powershell
cargo run -- --sample
```

---

## 目录结构

```
src/
├── main.rs              入口：日志初始化 + 启动窗口
├── app.rs               应用引导：主题、快捷键、主窗口
├── core/                主题系统、图标、命令管理、全局状态、撤销历史
├── project/             项目模型与持久化（JSON 文档）
├── timeline/            时间线模型与渲染
├── media/               媒体模型与媒体库面板
├── engine/              FFprobe 探测、播放头推进
├── services/            项目 / 媒体业务流程
├── ui/                  工作台、导航、预览、属性、状态栏、浮层、通用控件
└── utils/               时间码、格式化、时钟工具
assets/
├── icons/               内嵌线性图标（SVG 源码，编译期 include_bytes）
└── UI/                  UI/UX 设计参考稿
```

详细架构说明见 [DEVELOPMENT.md](DEVELOPMENT.md)。

---

## 快捷键

| 快捷键 | 功能 |
| --- | --- |
| Ctrl + N | 新建项目 |
| Ctrl + O | 打开项目 |
| Ctrl + S | 保存项目 |
| Ctrl + I | 导入素材 |
| Ctrl + E | 导出视频（未实现，会提示） |
| Ctrl + Z | 撤销 |
| Ctrl + Shift + Z / Ctrl + Y | 重做 |
| Ctrl + F | 聚焦搜索框 |
| Space | 播放 / 暂停 |
| ← / → | 上一帧 / 下一帧 |
| Delete | 删除选中片段 |
| Ctrl + = / Ctrl + - / Ctrl + 0 | 时间线放大 / 缩小 / 重置 |
| Esc | 关闭菜单 / 模态 / 提示 |

---

## 项目文件

项目保存为 `.frametale`（JSON）文档，包含项目参数、媒体库、时间线与播放头位置。默认保存目录为 `文档/FrameTale`。

保存采用「先写 `.tmp` 再原子替换」的方式，避免写入中断损坏已有项目文件。

---

## 验证状态

| 项目 | 结果 |
| --- | --- |
| `cargo check --all-targets` | 通过（无警告） |
| `cargo build` | 通过 |
| `cargo test` | 19 项测试全部通过 |
| Windows 原生窗口 | 正常启动（D3D11 渲染，RTX 4060 实测） |
| 主界面 | 菜单栏 / 媒体库 / 预览 / 属性 / 时间线 / 状态栏 均正常渲染 |
| 基础交互 | 菜单展开、面板切换、搜索（含中文输入法）、播放推进、轨道开关、撤销、导出未实现提示 均已实测 |

运行环境：Windows 11，rustc 1.100.1，MSVC Build Tools 18，Windows SDK 10.0.26100。

---

## 许可

Apache-2.0
