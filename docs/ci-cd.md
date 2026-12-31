# FrameTale CI/CD 方案

本文档说明 FrameTale 帧语的持续集成与持续发布设计，对应配置位于：

- [ci.yml](../.github/workflows/ci.yml)：PR / main 推送的格式、lint、单元测试与 Windows 构建流水线
- [release.yml](../.github/workflows/release.yml)：由 `vX.Y.Z` tag 触发的校验、Windows 构建、打包与 GitHub Release 发布流程

版本号、tag、Release 说明与产物命名规则以 [versioning.md](versioning.md)、[release-checklist.md](release-checklist.md) 为准。本方案只新增 workflow 与文档，不修改仓库设置、不自动推送代码或创建 Release。

## 1. 设计原则

1. **纯逻辑测试优先跨平台**：`core` / `project` / `timeline` / `media` / `engine` / `utils` 的 53 个单元测试不依赖窗口、音频设备与 Windows API，在 `ubuntu-latest` 上执行，反馈快、成本低。
2. **目标平台构建留作业**：真实产物是 Windows x64（MSVC + DirectX 11），在 `windows-latest` 上以 `x86_64-pc-windows-msvc` 目标验证构建与测试；当前作为 advisory 作业预留，稳定后升级为必需门禁。
3. **发布严格对齐仓库规范**：`release.yml` 自动校验 tag 格式、tag 与 `Cargo.toml`/`Cargo.lock` 一致性、`CHANGELOG.md` 四段结构、FFmpeg/FFprobe 说明；0.x 自动 `--prerelease --latest=false`。
4. **最小权限与人工确认**：CI 仅 `contents: read`；只有 `publish` 作业拥有 `contents: write`，并挂在 `release` Environment 上，配合 Environment 保护规则实现发布前人工审批。
5. **可追溯、不覆盖**：构建使用 `--locked`，`Cargo.lock` 与 `Cargo.toml` 不一致直接失败；已存在的 GitHub Release 拒绝覆盖，已发布 tag 不复用。

## 2. CI 流水线（ci.yml）

### 2.1 触发条件与并发

| 事件 | 说明 |
| --- | --- |
| `pull_request` → `main` | PR 门禁，执行全部作业 |
| `push` → `main` | 合并后回归验证，执行全部作业 |
| `workflow_dispatch` | 手动触发 |

- 并发组 `ci-${workflow}-${ref}`：PR 上新推送会取消同一 PR 的旧运行（节省资源），`main` 上不取消以便保留记录。
- 顶层权限 `contents: read`，不使用任何 secrets。

### 2.2 作业矩阵

| 作业名（检查名） | Runner | 超时 | 执行内容 | 定位 |
| --- | --- | --- | --- | --- |
| `fmt` | `ubuntu-latest` | 10 min | `cargo fmt --all -- --check` | 必需门禁 |
| `clippy` | `ubuntu-latest` | 30 min | 安装 Linux 系统依赖后执行 `cargo clippy --locked --all-targets -- -D warnings` | 必需门禁 |
| `test` | `ubuntu-latest` | 30 min | 安装 Linux 系统依赖后执行 `cargo test --locked --bins`（纯逻辑单元测试） | 必需门禁 |
| `windows-build (advisory)` | `windows-latest` | 45 min | `cargo build --locked --release --target x86_64-pc-windows-msvc`、`cargo test --locked --target x86_64-pc-windows-msvc`、上传 `frametale.exe`（保留 7 天） | 预留，暂不阻断 |

实现要点：

- 工具链统一使用 `dtolnay/rust-toolchain@stable`（edition 2024 需 Rust 1.85+，stable 满足）；`fmt`、`clippy` 分别声明对应 component，避免多余安装。
- 缓存使用 `Swatinem/rust-cache@v2`，Linux 与 Windows 以 `shared-key` 隔离；`test` 与 `clippy` 共享 `linux` 缓存。
- `clippy` 与 `test` 在编译前安装 Linux 系统开发库：`pkg-config libasound2-dev libwayland-dev libxkbcommon-dev libfreetype-dev libfontconfig1-dev libx11-dev`（提供 `alsa.pc`、`wayland-client.pc`、`freetype2.pc`、`fontconfig.pc`、`x11.pc` 等）。这些依赖来自 `cpal` 的 Linux ALSA 后端、`rfd` 的 Linux Wayland 后端与 GPUI 的字体/X11 栈，缺失时 `alsa-sys`、`wayland-sys` 等 `build.rs` 的 `pkg-config` 探测会直接失败；`release.yml` 的 Linux `test` 作业同样需要安装。
- `test` 指定 `--bins`，明确测试对象为二进制 crate 的单元测试；现有测试全部位于纯逻辑模块的 `#[cfg(test)]` 中，无需显示器、音频设备或 FFmpeg，但**仍需编译全部 crate 依赖**（GPUI、rfd、cpal 等），故必须安装上述系统库。
- `Cargo.toml` 中的 `windows` 依赖必须放在 `[target.'cfg(windows)'.dependencies]` 下。若声明为全局依赖，Linux 上会编译 `windows` → `windows-future` 并因 `windows_core::imp::IMarshal` / `marshaler` / `windows_threading::submit` 在非 Windows 平台缺失而报 E0425（PR #2 第二次运行暴露）。`raw-window-handle`、`rfd` 等跨平台 crate 保留在 `[dependencies]`。
- `clippy` 使用 `--all-targets -D warnings`，warning 即失败；Linux 上不编译的 Windows 专属分支（`services/window.rs` 中 `#[cfg(target_os = "windows")]`）由 `windows-build` 的构建与测试覆盖。
- 首次实测（PR #2）：`windows-build` 在 `windows-latest` 上 release 构建约 4 分钟、Windows 单元测试 38 个全部通过（测试步骤因需按 dev/test profile 重新编译依赖，耗时约 9 分钟），并成功上传 `frametale.exe`；Linux 端的 `clippy`/`test` 依次暴露两类问题并已修复：缺少 `libwayland-dev` 等系统库，以及 `windows` 依赖未按 target 隔离导致 `windows-future` 在 Linux 编译失败。
- `windows-build` 当前 `continue-on-error: true`（advisory）：
  - 不阻断 PR，便于先观察 GPUI / Windows SDK 在 GitHub Runner 上的构建稳定性与耗时；
  - 上传的 `frametale.exe` 仅作 CI 调试产物，命名不套用 `FrameTale-vX.Y.Z`，保留 7 天后自动清理；
  - **升级路径（待团队确认后执行）**：删除 `continue-on-error` 一行，在分支保护中把检查名 `windows-build (advisory)` 改为 `windows-build` 并加入必需检查，同时调整 `name`。

### 2.3 为什么没有在 CI 中拆出“纯逻辑库”

当前 `timeline`、`media` 通过 `ui::theme::layout` 与 `ui::icons::Icon` 引用了 GPUI 类型，纯逻辑模块尚无法脱离 `gpui` 依赖单独编译；二进制 crate 的测试也会编译全部依赖（含 GPUI、wgpu、rfd）。GPUI 0.3.0 提供 Linux 后端（`gpui_platform_linux`），因此 Linux Runner 可以 `cargo test` 跑完现有全部纯逻辑测试，但前提是：预装 Linux 系统开发库（见 2.2 实现要点），以及把 Windows 专属的 `windows` crate 隔离在 `[target.'cfg(windows)'.dependencies]`。缺少前者会在 `wayland-sys` 等构建脚本处因 `pkg-config` 找不到库而失败；缺少后者会在 `windows-future` 编译时报 `IMarshal` 等符号缺失（PR #2 两次运行分别暴露）。

后续如需加快流水线并去掉 Linux 系统库依赖，建议单独提交重构：把主题尺寸常量与图标枚举中的纯数据部分下沉到无 GPUI 依赖的 `core`/`theme-tokens` 模块，或将纯逻辑提取为独立 library crate，届时 `test`/`clippy` 可避免编译 GPUI/rfd 依赖，也无需安装上述系统库。

## 3. 发布流程（release.yml）

### 3.1 触发方式

- **主路径**：向 `main` 上已合并的发布提交推送 tag `vX.Y.Z`，触发 `push.tags: ['v*.*.*']`。
- **补充路径**：`workflow_dispatch` 输入已存在的 tag，用于失败后重跑（不会重建或覆盖已存在的 Release）。
- 禁止普通开发提交自动打 tag；打 tag 前须完成 [release-checklist.md](release-checklist.md) 与团队确认。

### 3.2 作业流转

```
push tag vX.Y.Z / workflow_dispatch(tag)
        │
        ▼
  [verify] ── 校验失败即中止，不构建、不发布
        │        输出 tag / version / prerelease + release-notes.md
        ├──────────────┐
        ▼              ▼
    [test]      [build-windows]
  (ubuntu,     (windows-latest, x86_64-pc-windows-msvc,
   安装系统库后  cargo build --release --locked,
   cargo test)  FrameTale-vX.Y.Z.zip + .sha256)
        │              │
        └──────┬───────┘
               ▼
        [publish]  environment: release, contents: write
          gh release create --verify-tag
          0.x: --prerelease --latest=false；≥1.0: --latest
```

### 3.3 `verify` 校验项（全部失败即阻断）

| 校验 | 规则来源 |
| --- | --- |
| tag 格式 `^v[0-9]+\.[0-9]+\.[0-9]+$` | versioning.md 2.1 |
| `Cargo.toml` `[package].version` 为 `X.Y.Z` 纯数字且与 tag 去 `v` 后一致 | versioning.md 1、2.1 |
| `Cargo.lock` 中 `frametale` 版本与 `Cargo.toml` 一致 | versioning.md 1、release-checklist.md 1 |
| `CHANGELOG.md` 存在 `## [X.Y.Z]` 小节，且包含 `### 核心简介 / 新增功能 / 问题修复 / 已知问题` 四个小节 | versioning.md 2.2、release-notes-template.md |
| 发布说明包含 `FFmpeg` 或 `FFprobe` 字样（说明提供方式） | versioning.md 2.2 |
| `Cargo.toml`/`Cargo.lock` 一致性另由构建与测试的 `--locked` 兜底 | release-checklist.md 1 |

校验通过后从 `CHANGELOG.md` 对应小节生成 `release-notes.md`（去掉版本标题行，保留四段正文，前置 `# FrameTale vX.Y.Z`），作为构建产物在作业间传递，避免发布说明在 Release 创建时被手工改写。

### 3.4 构建、打包与校验值

- `build-windows` 在 `windows-latest` 上执行 `cargo build --locked --release --target x86_64-pc-windows-msvc`，产出 `target/x86_64-pc-windows-msvc/release/frametale.exe`。
- 打包用 PowerShell `Compress-Archive`，zip 根目录仅含 `frametale.exe`，包名严格为 `FrameTale-vX.Y.Z.zip`（符合 versioning.md 2.3，不加前后缀）。
- 校验值写入 `FrameTale-vX.Y.Z.sha256`，内容为 `<64位小写SHA-256>  FrameTale-vX.Y.Z.zip`，可直接用 `sha256sum -c` 校验。
- 两个产物与 `release-notes.md` 均通过 `actions/upload-artifact@v4` 在作业间传递，保留 7 天。

### 3.5 发布门禁

- `publish` 依赖 `verify`、`test`、`build-windows` 全部成功，且声明 `permissions: contents: write`（仅此作业可写仓库）。
- 绑定 `environment: release`：在仓库 Settings → Environments 新建 `release` 并配置 Required reviewers（发版工程师/团队负责人），即可在真正创建 Release 前强制人工审批；未配置时仍直接执行，但不会创建 Release 以外的东西。
- 创建前执行 `gh release view "$TAG"`，若 Release 已存在则报错退出，落实“已发布 tag 不复用、不覆盖”。
- 使用 `gh release create ... --verify-tag` 确认远端 tag 存在；**不自动创建 tag**，tag 必须由发布负责人按规范手工推送。
- 0.x 版本固定追加 `--prerelease --latest=false`，不设为 Latest；从 1.0.0 起默认设为 Latest。
- 发布说明使用 `--notes-file` 注入由 `verify` 生成的 `release-notes.md`，标题固定 `FrameTale vX.Y.Z`。

## 4. 标准发布操作顺序

1. 功能/修复 PR 合入 `main`，CI 的 `fmt`、`clippy`、`test` 全绿（Windows 作业确认无回归）。
2. 单独 PR 更新 `Cargo.toml` 的 `version`（并按需运行 `cargo update -p frametale` 或构建一次同步 `Cargo.lock`），将 `CHANGELOG.md` 的 `[Unreleased]` 内容归档到 `## [X.Y.Z] - YYYY-MM-DD`，保留空的 `[Unreleased]`。
3. 合入 `main` 后，由发版负责人确认后推送 tag：`git tag vX.Y.Z && git push origin vX.Y.Z`。
4. `Release` workflow 自动校验 → 测试 → Windows 构建打包 → 等待 `release` Environment 审批（如已配置）→ 创建预发布 Release 与两个附件。
5. 按 [release-checklist.md](release-checklist.md) 在干净的 Windows 10/11 x64 环境下载 zip、核对 SHA-256、解压启动并完成冒烟测试，确认 `pre-release` 已勾选、未设为 Latest。
6. 回滚：不删除/不覆盖已发布 tag；撤回问题版本 Release 或标记不可用，将下载引导至上一可用版本，并以新的 Z 位版本号重新走流程。

## 5. 分支与协作规范（配套建议，本次不改仓库设置）

### 5.1 分支策略

- `main` 为唯一长期分支，始终可构建、可发布；禁止直接 push，所有改动经 PR 合入（推荐 Squash merge，保持线性历史）。
- 短期分支命名：`feat/<主题>`、`fix/<主题>`、`chore/<主题>`、`docs/<主题>`、`release/vX.Y.Z`（仅版本号与 CHANGELOG 变更）。
- 发布 tag 只打在 `main` 的合并提交上。

### 5.2 提交信息

采用 Conventional Commits 前缀 + 中文摘要，例如：

```
feat(timeline): 支持片段边缘裁剪
fix(media): 修正 FFprobe 无音轨时的解析
chore(ci): 新增 clippy 必需检查
docs(versioning): 补充 0.x 预发布规则
```

正文说明动机与影响范围；关联 issue 写在脚注 `Refs: #12` 或 `Closes #12`，便于 Release 条目追加 `(#编号)`。

### 5.3 PR 模板建议（后续可落到 `.github/pull_request_template.md`）

- 变更摘要与关联 Issue/PR（`Closes #N`）
- 变更类型（功能 / 修复 / 文档 / 工程化）
- 验证方式（本地 `cargo fmt --check`、`cargo clippy`、`cargo test`、Windows 冒烟项）
- 是否涉及版本号、CHANGELOG、发布产物命名
- 影响模块勾选（`core` / `ui` / `media` / `engine` / `timeline` / `project` / 工程化）
- 截图或交互验证记录（涉及 UI 时）

### 5.4 标签体系建议

`type:feature`、`type:bug`、`type:docs`、`type:ci`、`area:core`、`area:ui`、`area:media`、`area:engine`、`area:release`、`priority:P0/P1/P2`、`status:blocked`。

## 6. 分支保护 / 必需检查配置清单（仅文档说明，未实际修改）

在 GitHub 仓库 Settings → Rules / Branches 中为 `main` 配置：

1. 禁止直接 push，Require a pull request before merging。
2. Require approvals：至少 1 人；Dismiss stale approvals on new commits；Require conversation resolution。
3. Require status checks to pass before merging，必需检查选择：
   - `fmt`
   - `clippy`
   - `test`
   - 待 `windows-build` 稳定后，移除 `continue-on-error` 并将其检查名加入必需列表。
4. Require branches to be up to date before merging（确保检查跑在最新 `main` 上）。
5. Require linear history（配合 Squash merge）。
6. 禁止 force push / 删除 `main`。
7. 在 Environments 中创建 `release`，添加 Required reviewers（发版工程师/团队负责人），可限制仅允许 tag 规则触发。

> 以上设置需由仓库管理员在网页端或 `gh api` 执行，本方案不自动修改。

## 7. 安全与维护

- **最小权限**：CI 与 Release 顶层 `contents: read`；仅 `publish` 提升为 `contents: write`，且使用自动注入的 `github.token`，不维护长期 PAT。
- **依赖完整性**：所有 cargo 命令固定 `--locked`，防止 tag 构建时依赖漂移；`Cargo.lock` 已入库。
- **敏感信息**：workflow 不读取、不打印任何 secrets；构建日志仅输出公开的 tag/版本号与文件列表。
- **依赖更新建议**：后续可启用 Dependabot（`cargo` 与 `github-actions` 生态，周更），其 PR 同样受 `fmt/clippy/test` 门禁约束；Cargo 依赖升级须附带 `Cargo.lock` 变更与 Windows 构建验证。
- **第三方 Action**：当前使用 `actions/checkout@v4`、`actions/upload-artifact@v4`、`actions/download-artifact@v4`、`dtolnay/rust-toolchain@stable`、`Swatinem/rust-cache@v2`；如需更严格供应链控制，可后续改为按 commit SHA 固定并启用 Dependabot 更新。
- **异常上报**：若发现 tag 与版本不一致、Release 被覆盖、workflow 权限被异常提升或疑似密钥泄露，立即停止发布并在团队内上报，按回滚流程处理。

## 8. 后续演进项

1. **Windows 门禁升级**：确认 `windows-build` 在 GitHub Runner 稳定通过后，移除 advisory 标记并设为必需检查。
2. **加快 Linux 流水线**：将纯逻辑从 GPUI 依赖中解耦（独立 library crate 或 feature 门控），减少 `test`/`clippy` 编译时间。
3. **Windows 专属 lint**：在 Windows 作业中追加 `cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings`，覆盖 `#[cfg(target_os = "windows")]` 代码。
4. **安装包与签名**：后续若引入 NSIS/MSI 打包或 Windows 代码签名，可在 `build-windows` 后追加步骤，仍遵守 `FrameTale-vX.Y.Z` 命名与 SHA-256 留档。
5. **缓存与耗时监控**：关注 GPUI 依赖编译耗时，必要时按 `Cargo.lock` 哈希细化缓存 key 或使用更大 Runner。
