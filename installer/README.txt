FrameTale Video Editor 0.1.0-beta
============================

安装（任选一种）
----------------
1. 双击 FrameTaleSetup-0.1.0-beta.exe（单文件安装程序，推荐）
2. 或解压本压缩包后双击 install.cmd

安装位置：%LOCALAPPDATA%\Programs\FrameTale
安装过程不需要管理员权限：只写入当前用户目录、开始菜单快捷方式与 HKCU 注册表。

首次使用前请确认 FFmpeg
------------------------
FrameTale 调用 FFmpeg / FFprobe 完成元数据探测、缩略图、预览解码与导出。
程序按以下顺序查找（ffmpeg.exe 与 ffprobe.exe 都必须能找到）：

1. 环境变量 FRAMETALE_FFMPEG / FRAMETALE_FFPROBE 指定的路径
2. 程序安装目录（例如 %LOCALAPPDATA%\Programs\FrameTale）
3. 程序目录下的 tools 子目录
4. 当前工作目录
5. 系统 PATH

把 ffmpeg.exe 与 ffprobe.exe 放进安装目录即可（推荐 6.x 以上版本）。
未检测到 FFmpeg 时软件仍可启动，但预览解码、缩略图与导出都会明确提示不可用，
不会伪造成功。

卸载
----
设置 → 应用 → 已安装的应用 → FrameTale Video Editor → 卸载
或运行安装目录下的 uninstall.ps1。

默认保留用户数据（缓存、自动保存、最近项目）；
如需一并清理：powershell -ExecutionPolicy Bypass -File uninstall.ps1 -PurgeData

许可
----
FrameTale 本体：MIT（见 LICENSE）
FFmpeg / FFprobe：本软件不打包分发，请遵守其 LGPL / GPL 许可（见 THIRD-PARTY-NOTICES.txt）
