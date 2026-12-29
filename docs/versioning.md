# FrameTale 版本与发布规范

本文档定义 FrameTale 帧语的版本号规则、发布规则与版本信息来源。版本变更、打 tag 与 GitHub Release 均须遵循本规范。

## 1. 版本号规则

版本号采用 `X.Y.Z` 三段纯数字格式，**不添加** `-beta.N`、`-rc.N`、`+build` 等后缀或前缀（格式约束：`^\d+\.\d+\.\d+$`）。

| 位 | 名称 | 递增条件 |
| --- | --- | --- |
| X | 主版本 | 仅在重大功能变更时递增，须由用户通知后再变更 |
| Y | 功能版本 | 新增功能时递增 |
| Z | 修复版本 | 仅用于 bug 修复 |

- `X = 0` 的所有版本都是 beta 测试版，不视为稳定版。
- 版本号单一事实来源为 `Cargo.toml` 的 `[package].version`（当前为 `0.1.0`）；`Cargo.lock` 由 Cargo 自动同步，不手工修改。
- 源码中的版本显示统一通过 `env!("CARGO_PKG_VERSION")` 读取包版本，禁止在界面或业务代码中硬编码版本字符串。
- 版本号变更时同步更新 `CHANGELOG.md`：将 `[Unreleased]` 中对应条目归档到新版本小节，并保留空的 `[Unreleased]`。

## 2. 发布规则

### 2.1 Git tag

- tag 名称固定为 `vX.Y.Z`，必须与 `Cargo.toml` 的 `version` 严格一致。例如 `version = "0.1.0"` 对应 tag `v0.1.0`。
- 禁止使用带后缀的 tag（如 `v0.1.0-beta.1`），禁止 tag 与 `Cargo.toml` 不一致时发布。
- 打 tag 与对外发布须经团队确认后执行，普通开发提交不自动打 tag。

### 2.2 GitHub Release

- 0.x 版本一律勾选 **pre-release（预发布）**，且**不设为 Latest**。
- Release 说明固定使用以下四段结构，顺序不变：

  1. 核心简介
  2. 新增功能
  3. 问题修复
  4. 已知问题

- 与 issue 或 PR 有关的条目在条目末尾追加 `(#编号)`；同一关联多个编号写为 `(#12, #34)`；无关联不标注。
- 须在发布说明中写明 FFprobe / FFmpeg 的提供方式。当前版本不随包携带，要求用户自备并位于 `PATH` 中（FFmpeg 当前仅用于启动时检测版本，FFprobe 用于媒体元数据探测）。

### 2.3 安装包命名

- 安装包命名固定为 `FrameTale-vX.Y.Z`，可保留对应打包格式的扩展名（如 `FrameTale-v0.1.0.zip`、`FrameTale-v0.1.0.exe`），不得增加其他前缀或后缀。

### 2.4 发布留档与回滚

- 每次发布保留安装包、SHA-256 校验值与 Release 说明。
- 出现严重问题时回退到上一个可用版本：撤回问题版本或将其标记为不可用，将下载引导至上一版本，并尽快以修复版本发布；已发布 tag 不复用、不覆盖。

## 3. 版本号来源核查

| 位置 | 当前实现 | 结论 |
| --- | --- | --- |
| `Cargo.toml` `[package].version` | `0.1.0` | 唯一版本号来源 |
| `src/ui/app.rs` | `version: env!("CARGO_PKG_VERSION")` | 已从包版本读取 |
| 状态栏、关于对话框 | 使用 `FrameTaleApp.version` 渲染 | 已从包版本读取，无硬编码 |
| `Cargo.lock` | `frametale 0.1.0`，由 Cargo 维护 | 随构建自动同步 |
| Windows 文件版本资源 | 仓库无 `build.rs` 与 `.rc` 资源，可执行文件未嵌入 `FileVersion` / `ProductVersion` | 暂无额外来源；后续若引入，必须以 `CARGO_PKG_VERSION` 生成，不得手写 |

注：项目文件中的 `PROJECT_FORMAT_VERSION`（当前为 `1`）是 `.frametale` 数据格式版本，独立于应用版本号，不得混用。
