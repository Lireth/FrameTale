# FrameTale 开发说明

本文档面向后续迭代的开发者，说明技术选型、模块边界、核心机制与扩展方式。

## 1. 技术栈与版本

| 组件 | 版本 | 用途 |
| --- | --- | --- |
| Rust | Stable（edition 2024） | 应用语言 |
| GPUI | 0.3.0 | 原生 GPU 加速界面框架（Zed 出品） |
| gpui_platform | 0.3.0 | 按目标平台选择 GPUI 后端（Windows 使用 DirectX 11 渲染） |
| Tokio | 1.x | 后台运行时：FFprobe 子进程、文件读写、阻塞任务调度 |
| Serde / serde_json | 1.x | 项目文件与 FFprobe JSON 解析 |
| UUID | 1.x | 项目、轨道、片段、素材标识 |
| tracing / tracing-subscriber | 0.1 / 0.3 | 结构化日志 |
| rfd | 0.18 | Windows 原生文件对话框（IFileOpenDialog / IFileSaveDialog） |
| windows / raw-window-handle | 0.62 / 0.6 | 窗口还原（`ShowWindow(SW_RESTORE)`）所需的 Win32 调用 |
| FFmpeg / FFprobe | 外部工具 | 媒体探测；后续用于解码与导出 |

`Cargo.lock` 已提交，依赖版本锁定。GPUI 采用官方 `0.3.0` 发布版本，API 以本仓库锁定的源码为准。

## 2. 模块划分与依赖方向

```
main.rs
  └─ ui::app::FrameTaleApp（根视图，持有 AppState + ServiceStatus + Tokio Handle）
        ├─ ui::*            视图渲染（只读状态 + 通过 cx.listener 派发事件）
        ├─ core::commands   命令目录（与 UI 解耦的元数据）
        ├─ core::state      AppState（项目、选择、播放、界面状态）
        ├─ core::history    快照式撤销/重做
        ├─ project          项目模型与 .frametale IO
        ├─ timeline         轨道/片段模型、视图状态、缩放/刻度/滚动条几何
        ├─ media            素材模型、筛选、FFprobe 探测
        ├─ engine           播放时钟纯逻辑
        ├─ services         FFmpeg 检测、文件对话框、窗口控制
        └─ utils            时间码与格式化
```

约定：

- `core`、`project`、`timeline`、`media`、`engine`、`utils` 中的纯逻辑不依赖 GPUI 渲染类型（`timeline`/`media` 仅引用 `ui::icons::Icon` 与 `ui::theme` 常量用于展示映射），可直接单元测试。
- 所有视图代码通过 `impl FrameTaleApp` 的 `render_*` 方法拆分到 `ui/` 下各文件，共享 `FrameTaleApp` 的 `pub(crate)` 字段。
- 状态修改统一走 `AppState::mutate_project` / `try_mutate_project`，自动记录撤销快照并标记 `dirty`。

## 3. 主题系统

`ui/theme.rs` 是设计令牌的单一事实来源，与 `assets/UI/frametale-design-reference.html` 的 CSS 变量一一对应：

- 表面：`bg_primary / bg_panel / bg_panel_2 / bg_canvas / bg_input / bg_hover / bg_pressed`
- 强调色：`accent`（琥珀金 `#F0B94A`），仅用于主操作、播放头、当前选中
- 文本、描边、状态色、片段三色（视频/音频/图片）
- 圆角与布局尺寸：`layout::NAV_H / MEDIA_W / INSPECTOR_W / TIMELINE_H / TRACK_HEAD_W ...`

新增界面元素时应从 `Theme` 与 `layout` 取值，避免硬编码颜色和尺寸。图标位于 `assets/icons/*.svg`，由 `assets.rs` 通过 `include_bytes!` 内嵌，`ui/icons.rs` 中的 `Icon` 枚举负责映射。

## 4. 全局状态与数据流

```
用户操作（点击/拖动/快捷键）
   → FrameTaleApp 事件处理
   → dispatch(CommandId) / 直接调用状态方法
   → AppState 更新（必要时记录 History 快照）
   → cx.notify() 触发重绘
```

`AppState` 字段：

- `project: Project`：唯一可序列化的业务数据（设置、素材、轨道、片段）
- `project_path / dirty`：保存位置与未保存标记
- `history: History<Project>`：撤销/重做快照（上限 64）
- `selected_asset`：媒体库选中项
- `timeline: TimelineView`：播放头、缩放、滚动、选择、工具、吸附、拖动状态
- `playback: PlaybackState`：是否播放 + 会话编号（用于取消旧的计时任务）
- `ui: UiState`：展开的菜单、搜索词、分类、Toast、对话框、面板显隐、后台探测计数

`AppState::replace_project` 用于新建/打开项目：清空历史与选择、停止播放、重置时间线视图。

## 5. 命令管理机制

`core/commands.rs` 定义 `CommandId` 与 `CATALOG`（名称、快捷键、描述、`CommandStatus`）：

- `Implemented`：`FrameTaleApp::dispatch` 中执行真实逻辑
- `Planned`：界面统一显示「未实现」标签，点击时弹出 Toast「「XXX」尚未实现」，不会产生任何成功假象

新增命令步骤：

1. 在 `CommandId` 与 `CATALOG` 中添加条目；
2. 如需出现在菜单中，在 `ui/menu.rs` 对应 `*_MENU` 数组加入 `Command(id)`；
3. 在 `dispatch` 的 `match` 中实现分支（或先标记 `Planned`）；
4. 如需快捷键：在 `ui/app.rs` 的 `actions!` 中声明动作、`register_key_bindings` 中绑定、并在 `Render` 中挂载 `.on_action`。

菜单、工具栏、时间线工具条、快捷键对话框都从同一目录读取元数据，避免多处不一致。

## 6. 关键交互实现

- **自定义标题栏**：`WindowOptions.titlebar.appears_transparent = true` 隐藏系统标题栏；品牌区与中部空白区使用 `.window_control_area(WindowControlArea::Drag)` 实现原生拖动与双击最大化；最小化/最大化还原/关闭由 `services::window::toggle_maximize` 与 `window.minimize_window` 处理。
- **快捷键与输入焦点**：根元素 `.key_context("FrameTale").track_focus(...)`；搜索框 `.key_context("SearchInput")`，对话框输入框 `.key_context("DialogInput")`；快捷键上下文为 `FrameTale && !SearchInput && !DialogInput`，因此输入文字时不会误触发快捷键。
- **拖动交互**：刻度尺/轨道/滚动条/缩放滑杆只负责在 `on_mouse_down` 中开启拖动状态并记录几何边界（由 `canvas` 的 prepaint 写入 `Rc<RefCell<Option<Bounds<Pixels>>>>`）；实际拖动统一由根视图的 `on_mouse_move` 处理，指针离开局部控件后仍可继续拖动。
- **播放时钟**：`engine::playback` 为纯函数；`toggle_playback` 通过 `cx.spawn` + `background_executor().timer(16ms)` 以真实经过时间推进播放头，到达项目末尾自动停止；`playback.session` 保证暂停/重开后旧任务退出。
- **异步任务**：`FrameTaleApp` 持有 `tokio::runtime::Handle`。文件对话框、项目读写通过 `handle.spawn_blocking` 执行；FFprobe 通过 `handle.spawn(async { tokio::process::Command ... })` 执行；结果通过 `WeakEntity::update` 回到 UI 线程。
- **时间线几何**：`timeline::{content_width, scrollbar_metrics, slider_to_zoom, zoom_to_slider, major_tick_interval}` 为可测试的纯函数；渲染时据此定位刻度、片段、播放头、滚动条滑块。

## 7. 测试与验证

```bash
cargo check          # 类型检查
cargo test           # 单元测试
cargo build          # 调试构建
cargo build --release
cargo run            # 启动应用
```

单元测试分布在各模块的 `#[cfg(test)] mod tests` 中，重点覆盖纯逻辑：时间码、格式化、FFprobe 解析、素材筛选、项目模型与文件读写、历史栈、播放时钟、时间线几何、状态流转。

手动验收建议：

1. 启动后确认三段式布局与设计稿一致（顶部导航 / 媒体库 / 预览 / 属性 / 时间线 / 状态栏）。
2. 点击各菜单确认展开、切换、点击外部与 Esc 关闭；点击「导出视频」「分割」确认提示「尚未实现」。
3. 导入一个真实视频文件，确认素材卡片显示时长与分辨率；选中后右侧属性显示 FFprobe 元数据；双击素材确认片段出现在 V1 轨道。
4. 拖动播放头、点击播放/暂停、逐帧、缩放滑杆、适应按钮、添加轨道、锁定/静音/隐藏、删除片段、撤销/重做。
5. 保存项目后重新打开，确认素材与轨道恢复。

## 8. 已知限制与后续路线

- 预览渲染：当前仅有播放时钟；下一步接入 FFmpeg 解码 → 帧纹理上传 → GPUI 画布绘制，并在属性面板提供真实的画面参数。
- 导出管线：基于 FFmpeg 滤镜图合成时间线（concat/overlay/scale/atrim 等），提供进度与取消。
- 时间线编辑：片段拖拽移动、边缘裁剪、分割、吸附增强、多选与框选、轨道拖拽排序；轨道超出可视高度时增加纵向滚动（并同步轨道头列）。
- 文本输入：搜索框与项目名称输入目前使用 `KeyDownEvent::keystroke.key_char` 处理字符，后续替换为完整的 `EntityInputHandler` 实现以支持中文输入法组合与选区。
- 媒体库：缩略图生成与磁盘缓存（状态栏的缓存状态目前如实显示为「预览缓存未接入」）。
- 工程化：CI（Windows 上 `cargo fmt --check` / `cargo clippy` / `cargo test`）、崩溃日志与自动更新。

## 9. 已完成的交互验证

通过脚本化桌面操作（真实鼠标/键盘事件 + 截图）验证过：

- 启动与首帧渲染、三段式布局、状态栏运行信息（FFmpeg / FFprobe 真实版本）
- 文件菜单展开、导入素材（系统文件对话框 → FFprobe → 素材卡片 → 属性面板真实元数据）
- 素材选中、`Enter` / 双击添加到时间线（片段进入 V1 主视频轨道）
- 空格播放 / 暂停（播放头推进、时间码更新、播放按钮切换为暂停图标、状态栏显示「播放中」）
- 保存项目（系统保存对话框 → `.frametale` JSON 写入磁盘，含真实素材元数据与片段）
- 导出视频、分割等未实现入口弹出「尚未实现」Toast
- 项目设置对话框（切换帧率并保存 → 预览信息、属性面板、Toast 与未保存标记同步更新）
- 键盘快捷键 / 关于对话框、视图菜单隐藏媒体库、时间线缩放、轨道锁定、分类标签、搜索输入与清空
