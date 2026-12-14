# FrameTale 开发说明

本文档描述 FrameTale 的分层结构、扩展方式与开发约定。

## 1. 设计原则

1. **单一样式来源**：所有颜色、尺寸、字体来自 `core/theme.rs`，面板与控件不内联硬编码色值。
2. **状态单向流动**：`core/state.rs::AppState` 是唯一数据源；面板只读，修改统一经过命令层。
3. **命令即契约**：每个动作在 `core/commands.rs` 中登记显示名、快捷键与可用性（可用 / 禁用并附原因 / 未实现并附原因）。UI 必须按真实状态渲染。
4. **不伪造成功**：未实现的功能只给出「未实现」提示，不产生虚假的成功反馈。
5. **可撤销的修改**：改动项目数据的操作先调用 `AppState::begin_change()` 记录快照。

## 2. 分层结构

```
main.rs          进程入口、日志
app.rs           主题注入、快捷键注册、窗口创建
├─ core          跨层基础设施
│   ├─ theme     设计令牌（颜色 / 尺寸 / 圆角 / 间距 / 字体）
│   ├─ icons     内嵌 SVG 图标 + 着色渲染
│   ├─ actions   GPUI Action 定义（快捷键目标）
│   ├─ commands  命令表、菜单定义、可用性判定
│   ├─ state     AppState：项目 / 媒体 / 时间线 / 选择 / 播放 / 历史
│   └─ history   快照式撤销重做
├─ project       项目模型 + 版本化 JSON 持久化 + 最近打开列表
├─ media         素材模型 + 媒体库面板
├─ timeline      轨道 / 片段模型 + 时间线渲染
├─ engine        FFprobe 探测、FFmpeg 缩略图、探测缓存、播放推进、视频预览解码、
│                时间线渲染计划（预览 / 导出共用）、导出管线与结果校验
├─ services      项目与媒体的业务流程（后台线程执行）
├─ ui            工作台与各面板视图
└─ utils         时间码、格式化、路径、时钟
```

依赖方向：`ui → services / engine / core`，`services → project / media / engine`，模型层不依赖 UI。

## 3. 主题系统

`core/theme.rs` 中的 `Theme` 作为 GPUI 全局对象注册：

```rust
Theme::init(cx);              // 启动时写入全局
let theme = Theme::global(cx); // 任意位置读取
```

- 颜色语义与设计稿一致：表面（`bg_*`）、强调（`accent*`，仅用于主操作 / 播放位置 / 当前选中）、文字（`text_*`）、描边（`border*`）、状态（`success / warning / danger / info`）、片段（`clip_*`）。
- 尺寸令牌在 `theme::metrics`，圆角在 `theme::radius`，间距在 `theme::space`。
- 字体：`FONT_UI`（Segoe UI Variable Text）、`FONT_MONO`（Cascadia Mono），均使用 Windows 系统字体，无外部资源。

修改主题只需改 `Theme::dark()`，全局生效。

## 4. 命令管理

`core/commands.rs`：

```rust
pub enum CommandId { SaveProject, ExportVideo, /* ... */ }

pub enum Availability {
    Ready,
    Disabled(&'static str),      // 已实现但条件不满足
    NotImplemented(&'static str) // 尚未实现
}
```

- 菜单条目由 `menu_entries(MenuId)` 返回，渲染时逐个查询 `availability(&state)`。
- 工具栏按钮同样通过 `CommandId::availability` 决定是否可点击。
- 新增命令的步骤：
  1. 在 `CommandId` 中增加变体，补 `label()` / `shortcut()` / `availability()`；
  2. 如需快捷键，在 `core/actions.rs` 增加 Action，并在 `app.rs::register_key_bindings` 绑定；
  3. 在 `ui/workbench.rs::dispatch` 中实现执行逻辑；
  4. 如需出现在菜单，加入对应 `menu_entries`。

未实现命令的 `dispatch` 分支保持为空即可——可用性检查会在执行前拦截并弹出提示。

## 5. 状态与撤销

`AppState` 持有：

- `project`：项目参数与保存路径
- `media`：素材集合 + 搜索词 + 分类
- `timeline`：轨道、片段、播放头、缩放
- `selection`：`None / Asset / Track / Clip`
- `playing` + `play_token`：播放状态与循环令牌
- `history`：快照栈（上限 64 步）
- `panes`：面板可见性
- `ffprobe`：探测结果

修改项目数据的标准写法：

```rust
self.state.begin_change();      // 记录修改前快照
/* 修改数据 */
self.state.mark_dirty();        // 标记未保存
cx.notify();                    // 请求重绘
```

撤销 / 重做通过 `AppState::undo()` / `redo()` 恢复快照，会同时清空选择。

## 6. 播放

播放由 UI 侧「预览泵」驱动（`Workbench::ensure_preview_pump` / `preview_tick`，约 60 次/秒）：

- 播放中按墙钟推进 `timeline.playhead_ms`（单次跳变夹取 250ms，卡顿后不会飞出去），逻辑仍是 `engine/playback.rs` 的纯函数；
- 同一帧里推进播放头后立即对齐预览帧（见第 10 节），播放头、时间码、预览画面三者同源；
- 暂停、逐帧、拖动进度条、拖动时间线播放头都会唤起泵，空闲时泵自动退出，不占用 CPU。

## 7. 媒体导入与素材缓存

`services/media_service.rs`：

1. `pick_media_files()`：调用原生文件对话框（阻塞调用，运行在后台线程）；
2. `import_paths()`：按扩展名判定素材类型，去重后调用 ffprobe 获取时长 / 分辨率 / 帧率 / 编码 / 声道；
3. 探测不到时仍会导入，但元数据留空并在 `MediaAsset::note` 记录真实原因（状态栏与属性面板会展示）。

支撑模块：

- `engine/probe.rs`：ffprobe 探测与 JSON 解析；静态图片（PNG / JPEG / WebP）按扩展名与 `format_name` 判定为图片，不会被误判为视频。
- `engine/probe_cache.rs`：探测结果按「路径 + 大小 + 修改时间」缓存到 `%LOCALAPPDATA%\FrameTale\probe-cache.json`，文件未变化时不再启动 ffprobe。
- `engine/thumbnail.rs`：ffmpeg 抽取缩略图（视频取 10% 处、图片直接缩放），缓存到 `%LOCALAPPDATA%\FrameTale\thumbnails\`，缓存键同样包含大小与修改时间。
- 导入、探测、缩略图全部在后台线程池执行，UI 线程不做阻塞 I/O；完成后通过 `cx.update` 回写状态。

去重与缺失：

- 路径比较使用 `utils::paths::normalize_key`（统一分隔符 + 小写），Windows 大小写不敏感；
- 打开项目时 `MediaLibrary::check_files` 重新检测源文件，缺失素材在卡片、属性面板与状态栏明确标注；
- 缩略图是运行期派生数据，不写入项目 JSON。

ffprobe 查找顺序：`FRAMETALE_FFPROBE` 环境变量 → 程序目录 → `程序目录/tools` → 当前目录 → `PATH`。
ffmpeg 查找顺序相同，环境变量为 `FRAMETALE_FFMPEG`。

## 8. 项目格式与保存

- 统一扩展名 `.frametale`，文档顶层包含 `schema_version`、`project`、`media`、`timeline`；
- `schema_version` 当前为 4，`persistence::migrate` 负责把旧版本升级到当前版本（v1 → v2 补齐素材文件状态字段，v2 → v3 补齐片段源入点，v3 → v4 补齐音量与音频开关），未来新增版本只需追加一个分支；
- 保存流程：同目录临时文件 → `sync_all` → 尽力备份 `.bak` → 原子 `rename` 替换，失败时清理临时文件并如实返回错误；
- 运行期保存走「UI 生成文档快照 → 后台线程写盘 → UI 回写状态」两阶段，并用 `edit_seq`
  判断保存期间是否又有新修改（有则保持未保存），避免「显示已保存但内容没写进去」；
- 读取同样在后台：`load_for_open`（含 `.bak` 回退与结构体检）→ `apply_loaded`；
- 项目 JSON 只记录素材路径与元数据，不内嵌媒体二进制；`Project::path` 为运行期字段，不写入文件；
- 最近打开列表保存在 `%APPDATA%\FrameTale\recent-projects.json`，最多 10 条，文件缺失的条目在界面中标注，写回在后台完成；
- 自动保存见第 8.1 节。

## 8.1 自动保存与崩溃恢复

`services/autosave.rs`：

- **自动保存**：`Workbench::ensure_autosave_pump` 每 5 秒判定一次，满足
  「有未保存修改 + 内容静止 ≥2.5s + 距上次 ≥15s」才写盘；写入
  `%LOCALAPPDATA%\FrameTale\autosave\<项目ID>.frametale` 与同名 `.json` 元信息，
  **不改动项目主文件**；手工保存成功后删除对应自动保存。
- **崩溃判定**：启动写 `session.json`，正常退出（`on_window_closed` / 退出命令）删除；
  下次启动若残留标记，且存在可恢复的自动保存，就弹出恢复面板。
- **恢复**：`restore_autosave` 在后台读取文档，载入后把项目标记为「未保存」，
  并提示用户另存；「丢弃」直接删除该副本。
- 面板最多列出 3 条（按时间倒序），7 天以上的遗留副本在启动时清理。

## 9. 时间线编辑

数据模型（`timeline/model.rs`）：

- 时间基准统一为整数毫秒，缩放仅影响渲染换算；
- `Clip` 同时记录时间线位置 `start_ms`、持续时长 `duration_ms`、源素材入点 `source_in_ms`、音量 `volume` 与音频开关 `audio_enabled`；
- `Track` 状态包含 `muted / locked / hidden`，数组顺序即界面自上而下的轨道顺序；
- `scroll_ms`、`scroll_y_px`、`pixels_per_second` 为视图状态，其中滚动偏移不写入项目文件。

编辑逻辑集中在 `services/timeline_service.rs`：加入素材、移动（可跨兼容轨道）、裁剪入点 / 出点、分割、删除、复制粘贴、复制一份、新增 / 删除轨道、按顺序首尾相接、音量设置、音视频分离。所有修改只作用于数据模型，历史快照由调用方在操作前通过 `begin_change()` 记录，失败时 `discard_last_change()` 丢弃空步骤。

- **首尾相接**：把选中片段按当前开始时间排序后连续摆放，保留入点与时长，只消除空隙；
- **音视频分离**：原视频片段保留画面并关闭内嵌音频，在音频轨道生成一个引用同一素材、同一入点与时长的音频片段；
- **音量**：0 为静音、1 为原始音量、上限 +6 dB，导出时逐片段应用。

交互（`timeline/view.rs` + `Workbench`）：

- 媒体库素材可拖入时间线（带落点预览），双击可直接放到播放头；
- 拖动片段移动、拖动左右 9px 边界裁剪；Shift 追加选择、Ctrl 切换选择，多选可整体移动；
- 刻度与播放头可拖动定位，拖拽到视口边缘会自动横向滚动；
- 滚轮上下滚动轨道区，Shift + 滚轮横向滚动；缩放改变时保持滚动锚点。

快捷键：`Ctrl C / Ctrl V / Ctrl D` 复制、粘贴、复制一份；`Ctrl B` 在播放头分割；`Delete` 删除选中片段；`Ctrl Z / Ctrl Shift Z` 撤销重做。

## 10. 预览解码

`engine/decoder/` 负责把时间线上的播放头变成真实画面，核心约束是「UI 线程绝不解码」：

| 模块 | 职责 |
| --- | --- |
| `mod.rs` | 请求 / 交付协议、解码工作线程、硬件能力选择、会话复用与重启、预取、错误上报 |
| `session.rs` | 单个 ffmpeg 子进程会话：参数拼装、顺序读帧线程、stderr 排空、缓冲回收 |
| `hardware.rs` | `ffmpeg -hwaccels` 解析 + 真实单帧解码验证（日志中的 `pix_fmt:` 必须落在显存格式上） |
| `cache.rs` | 容量受限的 LRU 帧缓存（按字节计），记录每帧真实解码方式 |
| `timing.rs` | 帧序号 ↔ 毫秒换算、逐帧步进、预览尺寸计算（纯函数，带测试） |

数据流：

1. `AppState::preview_target()` 由播放头算出「素材 + 源时间 + 帧序号 + 缓存键」；
2. `DecoderService::request()` 把请求送进解码线程，返回自增请求号；
3. 解码线程按 `-ss` 精确定位启动 ffmpeg，pipe 输出 BGRA，逐帧读取；
4. 帧包装成 `gpui::RenderImage`（像素缓冲直接移交，无额外拷贝），通过 `take_delivered()` 交给 UI；
5. UI 只接受「请求号不旧于当前、且属于当前素材」的帧，过期结果直接丢弃。

关键行为：

- 输出统一用项目帧率（`fps=` 滤镜），因此任意素材都满足「帧序号 × 1/fps = 时间」；
- 顺序播放复用同一会话，播放时预取 4 帧，暂停预取 2 帧；超过 60 帧的跳跃走重新定位；
- 暂停拖动先去抖（安静窗口 30ms、最长 140ms），快速拖动不会为每格位置重启 ffmpeg；
- 帧缓存上限 64MB（1080p 约 8 帧），命中的帧直接交付，不重复解码；
- 硬件加速按 NVDEC → AMF → QSV → D3D11VA 顺序，**每种编码单独验证**，验证不通过就整段回退 CPU 并把原因记进状态；
- 状态栏与预览角标显示的「硬解」必须在当前会话真的产出过帧后才成立，素材切换 / 缓存命中都会同步更新；
- `FRAMETALE_DECODER=cpu` 可强制软解，`FRAMETALE_DECODER=d3d11va` 等可强制指定加速器（仍会验证）。

预览错误按真实原因展示：素材缺失、音频片段、播放头无画面、解码失败、解码超时，各有独立文案，不会用占位图伪装成画面。

## 11. 导出管线

### 11.1 渲染计划（预览与导出共用）

`engine/render_plan.rs` 把项目数据解释为可执行的媒体任务，是「同一套时间线语义」的唯一实现：

- 画面层：轨道数组自上而下，导出按逆序叠加（底层先画），因此 V2 叠加在 V1 主视频之上；
- 声音：所有未静音轨道参与混音；视频片段默认携带音频，`audio_enabled=false`（音视频分离后）不再重复混音；
- 时间：`start_ms` 为时间线位置，`duration_ms` 为占用时长，源区间为 `[source_in_ms, source_in_ms + duration_ms)`；
- `source_time_at()` 同时服务预览取帧与导出裁剪，避免两套换算；
- 缺失素材、占位素材、无画面内容等会直接返回错误，不会静默跳过片段。

### 11.2 滤镜图

`engine/export/filter.rs` 生成纯数据（输入列表 + `-filter_complex`），不启动进程：

1. 每个画面片段一个输入：`-ss 入点 -t 时长 -i 文件`；图片使用 `-loop 1 -framerate fps -t 时长`；
2. 统一帧率与画布：`fps` → `scale=W:H:force_original_aspect_ratio=decrease:force_divisible_by=2` → `pad` 补边 → `setsar=1` → `format=yuv420p`；
3. 用 `setpts=PTS+start/TB` 把片段平移到时间线位置，再以 `overlay=...:enable='between(t,start,end)'` 叠加；
4. 音频统一 `aresample` / `aformat` / `volume` / `adelay`，最后 `amix=normalize=0` 求和、`alimiter` 限幅、`apad` + `atrim` 对齐总时长；
5. 输出 `-t 总时长`，确保音视频长度一致。

### 11.3 编码器与回退

`engine/export/hardware.rs` 对 NVENC / AMF / QSV / libx264 各做一次**真实 6 帧编码**，产物为空或进程失败即视为不可用，结果按 ffmpeg 路径缓存。

优先级：NVENC → AMF → QSV → libx264。仅当硬件编码器**在产生任何进度之前失败**时才判定为初始化失败并回退软件编码；中途失败（显存耗尽、设备丢失）如实报错，不掩盖问题。

### 11.4 任务与清理

`engine/export/job.rs`：

- 独立线程执行编码，stdout 读取线程解析 `-progress pipe:1`（`out_time_us` → `out_time` → `out_time_ms`），stderr 保留末尾若干行用于报错；
- 先写 `<名称>.partial.mp4`，成功后才替换目标文件；失败 / 取消会删除临时文件，已有输出文件不受影响；
- 目标已存在时必须经 UI 二次确认；输出路径与素材路径相同会被拒绝；
- 取消通过原子标志通知任务线程终止 ffmpeg，`Drop` 时再次确保进程不会成为孤儿；
- 进度事件包含阶段、已处理时长、帧数、fps、速度、编码器与提示。

### 11.5 结果校验

`engine/export/verify.rs` 用 ffprobe 比对渲染计划：文件存在且非空、视频流为 H.264、音频流为 AAC（时间线有音频时）、采样率 / 声道、分辨率、帧率（±0.02）、时长（约 2 帧容差）。任一项失败都会逐项展示，不会被「文件已生成」掩盖。未检测到 ffprobe 时标记为「未校验」，不会伪装成通过。

### 11.6 UI 状态

`core/state.rs::ExportState` 持有参数、输出路径、编码器检测结果、进度、任务句柄与报告；`ui/overlays.rs` 的导出面板按任务阶段切换「参数设置 / 进度与校验结果」，状态栏在导出期间同步显示进度。关闭面板不会中断任务。

## 12. 图标

图标为 16×16 单色 SVG，存放于 `assets/icons/`，通过 `include_bytes!` 内嵌，运行时：
`svg().data(Icon::X.bytes()).text_color(color)`，由 GPUI 用给定颜色着色。
新增图标：放入 `assets/icons/`，在 `core/icons.rs` 的 `Icon` 枚举与 `bytes()` 中各加一行。

## 13. 开发命令

```powershell
cargo check --all-targets     # 类型检查
cargo build                   # 构建
cargo run                     # 运行
cargo run -- --sample         # 运行并载入示例项目（界面预览用）
cargo run -- --open <项目>     # 启动时打开指定 .frametale 项目
cargo run -- --import <文件…>  # 启动时批量导入素材（路径可含中文）
cargo test                    # 单元测试（133 项）
cargo clippy --all-targets    # 静态检查（可选）
cargo fmt                     # 格式化

# 发布打包：免安装 ZIP + 单文件安装程序（target\package）
powershell -ExecutionPolicy Bypass -File installer\build-package.ps1

# 应用内端到端自检（真实 ffprobe / ffmpeg / 持久化 / 导出，输出 JSON 报告）
target\release\FrameTale.exe --self-test D:\out\report.json `
    --self-test-media D:\素材 --self-test-export D:\out\test.mp4
```

### 13.1 性能采样

- `FRAMETALE_PERF_LOG=1`：把主线程 `render()` 耗时按 120 帧聚合写入
  `%LOCALAPPDATA%\FrameTale\perf.log`（配合 `FRAMETALE_PERF_TRUNCATE=1` 清空历史）；
- `FRAMETALE_NO_CULL=1`：关闭时间线视口裁剪，用于 A/B 对比；
- `FRAMETALE_PERF_REPORT=1` 时 `cargo test` 会跑 `services::perf_tests`，
  打印 100 / 1000 / 10000 片段的时间线操作、快照、序列化与项目读写耗时；
- `FRAMETALE_PERF_PROJECT_OUT` + `FRAMETALE_PERF_PROJECT_CLIPS` 可生成指定片段数的
  压力测试项目。

### 13.2 打包与安装

- `installer/build-package.ps1`：复制 release exe 与文档到 `target\package`，
  生成 ZIP，并用 `rustc` 编译 `installer/stub.rs`（自解压 stub）后追加载荷，
  产出单文件安装程序；
- `installer/install.ps1`：按用户安装到 `%LOCALAPPDATA%\Programs\FrameTale`，
  创建开始菜单 / 桌面快捷方式、HKCU 卸载项与 `.frametale` 关联，无需管理员权限；
- `installer/uninstall.ps1`：移除上述内容，默认保留用户数据（`-PurgeData` 可清理）；
- 所有 `.ps1` 必须保存为 **UTF-8 with BOM**，否则 Windows PowerShell 会按 ANSI 解析导致中文乱码与语法错误。

单元测试（133 项）覆盖：时间码格式化、时长与文件大小格式化、时间戳与相对时间、撤销栈（含内存预算）、时间线缩放与播放头夹取、媒体筛选、路径归一化、ffprobe JSON 解析（含图片判定）、探测缓存命中规则、缩略图缓存键、导入去重与失败处理、项目保存 / 加载与版本迁移、项目结构修复、最近项目列表、播放推进、预览解码（帧换算、逐帧步进、预览尺寸、缓存淘汰、硬件加速解析、ffmpeg 参数），以及渲染计划（层级 / 出入点 / 混音 / 静音 / 隐藏 / 缺失素材）、滤镜图与编码参数、硬件编码器选择、进度解析、导出校验容差、导出取消清理、拼接 / 音量 / 音视频分离、自动保存元信息。

`FRAMETALE_ACCEPTANCE_MEDIA=<目录>` 时额外执行端到端验收测试：真实 ffprobe 探测一批媒体、ffmpeg 生成缩略图、保存项目后重新读取并校验。

`FRAMETALE_ACCEPTANCE_PROJECT_OUT=<路径>` 配合上一项，会额外生成一份「多段不同分辨率视频首尾相接」的验收项目，可直接 `--open` 用于播放验证。

`FRAMETALE_DECODE_FIXTURE=<视频文件>` 时额外执行真实解码测试：连续取三个相邻时间点的帧，校验交付帧尺寸、请求序号与会话复用次数，并打印实际生效的解码方式。

`FRAMETALE_CANCEL_FIXTURE=<视频文件>` 时执行真实取消测试：启动编码 → 收到 Started 后取消 → 断言收到 Cancelled、无目标文件、无 `.partial.mp4`。

`FRAMETALE_EXPORT_FIXTURE=<目录>` 时执行真实导出验收：取目录中前 3 个视频，组装多片段主轨 + 叠加轨 + 分离音频轨，使用当前可用编码器导出并逐项校验。可选：

- `FRAMETALE_EXPORT_OUT=<文件>`：输出位置（会保留文件）；
- `FRAMETALE_EXPORT_PROJECT_OUT=<项目>`：保存一份同内容的 `.frametale`，可直接 `--open` 检查时间线。

`--self-test <报告> --self-test-media <目录> --self-test-export <文件>` 在**真实应用进程**中跑
「新建 → 导入 → 加入时间线 → 移动 → 裁剪 → 分割 → 预览 → 播放 → 保存 → 重开 → 导出 → 复核」
12 步并输出 JSON 报告；设置 `FRAMETALE_SELFTEST_QUIT=1` 时结束后自动退出。

## 14. 依赖说明

- `gpui` 与 `gpui_platform` 版本锁定在 `0.3.0`，`Cargo.lock` 已提交。
- `gpui_platform::application()` 负责选择 Windows 平台后端，无需自行实现 `Platform`。
- 若需升级 GPUI，先确认 `gpui_platform` 同步版本，再重新跑 `cargo check`。

## 15. 下一步计划

1. 预览合成：多轨叠加、变换与透明度，与导出的层级规则保持同源；
2. 音频播放：与视频共用的时钟与音画同步；
3. 转场、字幕与关键帧；
4. 双遍编码 / 码率控制策略与更细的硬件编码参数；
5. 渲染缓存、代理媒体与后台导出队列。
