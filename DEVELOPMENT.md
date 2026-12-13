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
├─ project       项目模型 + JSON 持久化
├─ media         素材模型 + 媒体库面板
├─ timeline      轨道 / 片段模型 + 时间线渲染
├─ engine        FFprobe 探测、播放推进（纯函数）
├─ services      项目与媒体的业务流程
├─ ui            工作台与各面板视图
└─ utils         时间码、格式化、时钟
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

当前阶段播放头由前台定时任务推进（约 30 次/秒），逻辑在 `engine/playback.rs`（纯函数，带测试）。
`play_token` 保证同一时刻只有一条推进任务；暂停时自增令牌使旧任务退出。

真实视频解码将在后续接入 `engine` 层，预览画布会从 `AppState::clip_at_playhead()` 取当前片段。

## 7. 媒体导入

`services/media_service.rs`：

1. `pick_media_files()`：调用原生文件对话框（阻塞调用，运行在后台线程）；
2. `import_paths()`：按扩展名判定素材类型，调用 ffprobe 获取时长 / 分辨率 / 帧率 / 编码 / 声道；
3. 探测不到时仍会导入，但元数据留空并在 `MediaAsset::note` 记录真实原因（状态栏与属性面板会展示）。

ffprobe 查找顺序：`FRAMETALE_FFPROBE` 环境变量 → 程序目录 → `程序目录/tools` → 当前目录 → `PATH`。

## 8. 时间线渲染

- 模型以毫秒计时，缩放只影响渲染换算：`ms_to_px` / `px_to_ms`。
- 刻度步长随缩放切换（`tick_steps`），标尺刻度用 `canvas` 直接绘制四边形。
- 片段为绝对定位元素，宽度由 `duration_ms * px_per_second` 计算。
- 播放头贯穿刻度与全部轨道，是时间线上唯一的金色元素。

## 9. 图标

图标为 16×16 单色 SVG，存放于 `assets/icons/`，通过 `include_bytes!` 内嵌，运行时：
`svg().data(Icon::X.bytes()).text_color(color)`，由 GPUI 用给定颜色着色。
新增图标：放入 `assets/icons/`，在 `core/icons.rs` 的 `Icon` 枚举与 `bytes()` 中各加一行。

## 10. 开发命令

```powershell
cargo check --all-targets     # 类型检查
cargo build                   # 构建
cargo run                     # 运行
cargo run -- --sample         # 运行并载入示例项目（界面预览用）
cargo test                    # 单元测试
cargo clippy --all-targets    # 静态检查（可选）
cargo fmt                     # 格式化
```

单元测试覆盖：时间码格式化、时长与文件大小格式化、时间戳换算、撤销栈、时间线缩放与播放头夹取、媒体筛选、ffprobe JSON 解析、播放推进。

## 11. 依赖说明

- `gpui` 与 `gpui_platform` 版本锁定在 `0.3.0`，`Cargo.lock` 已提交。
- `gpui_platform::application()` 负责选择 Windows 平台后端，无需自行实现 `Platform`。
- 若需升级 GPUI，先确认 `gpui_platform` 同步版本，再重新跑 `cargo check`。

## 12. 下一步计划

1. 接入解码：基于 FFmpeg 输出到 GPU 纹理，驱动预览画布；
2. 编辑能力：片段拖拽 / 裁剪 / 分割、轨道增删、吸附；
3. 导出管线：按时间线合成并编码；
4. 渲染缓存与播放性能优化。
