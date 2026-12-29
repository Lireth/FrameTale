# FrameTale 发版检查单

发布前逐项确认并勾选；未通过项不得发布。规则依据见 [versioning.md](versioning.md)。

## 1. 版本号与变更清单

- [ ] `Cargo.toml` 的 `[package].version` 为 `X.Y.Z` 三段纯数字，无 `-beta.N` 等后缀或前缀。
- [ ] 版本递增符合规则：X 仅在用户通知的重大功能变更时递增，Y 用于新增功能，Z 仅用于 bug 修复。
- [ ] `cargo check --locked`、`cargo test --locked` 通过，`Cargo.lock` 与 `Cargo.toml` 一致。
- [ ] `CHANGELOG.md` 已更新：`[Unreleased]` 内容归档到新版本条目，结构为核心简介 / 新增功能 / 问题修复 / 已知问题。
- [ ] 应用版本号无 `Cargo.toml` 之外的手写来源；界面与 Windows 文件版本资源（如有）均从包版本读取。

## 2. 关联标记

- [ ] 与 issue 或 PR 有关的条目末尾已追加 `(#编号)`；多个编号写为 `(#12, #34)`；无关联条目未标注。

## 3. 构建与产物

- [ ] 构建环境可用：Windows 10/11 x64、Rust Stable（edition 2024）、MSVC 生成工具、Windows SDK、支持 DirectX 11 的图形环境。
- [ ] `cargo build --release --locked` 成功，产出 `target/release/frametale.exe`。
- [ ] 安装包命名校验：产物主文件名严格为 `FrameTale-vX.Y.Z`（可带 `.zip` / `.exe` 扩展名），无其他前后缀。
- [ ] 在干净的 Windows 10/11 x64 环境验证产物可安装/解压、可启动且首帧渲染正常。
- [ ] 关键功能冒烟通过：启动布局、菜单展开与关闭、导入素材（FFprobe 探测）、添加片段到时间线、播放头与撤销/重做、保存并重新打开项目、未实现入口提示「尚未实现」。
- [ ] 已记录安装包 SHA-256 校验值并随产物归档。

## 4. Tag 与 GitHub Release

- [ ] **tag 与 Cargo.toml 一致**：tag 名称为 `vX.Y.Z`，且 `v` + `Cargo.toml` 的 `version` 与之一致。
- [ ] **0.x 勾选预发布**：版本号以 `0.` 开头时，GitHub Release 已勾选 pre-release，且未设为 Latest。
- [ ] Release 说明按「核心简介 / 新增功能 / 问题修复 / 已知问题」四段结构填写。
- [ ] Release 说明已写明 FFprobe / FFmpeg 的提供方式（当前版本：不随包携带，需用户自备并加入 `PATH`）。

## 5. 发布与回滚

- [ ] 对外发布、上传或覆盖正式版本前已获得用户或团队确认。
- [ ] 已保留上一可用版本的安装包、校验值与 Release 说明。
- [ ] 已确认回滚方案：出现严重问题时撤回问题版本或标记不可用，将下载引导至上一版本，并以新的修复版本号重新发布（不复用已发布 tag）。
