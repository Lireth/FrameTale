//! 外部进程调用工具。
//!
//! ffprobe / ffmpeg 均为控制台程序，Windows 下必须隐藏控制台窗口，
//! 否则每次探测都会闪出一个黑框。

use std::path::Path;
use std::process::Command;

/// 构造一个不弹控制台窗口的命令（Windows 下有效，其他平台无操作）。
pub fn hidden_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

/// 在 PATH 中查找可执行文件（Windows 使用 `where`，其他平台使用 `which`）。
pub fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let locator = "where";
    #[cfg(not(windows))]
    let locator = "which";

    let output = hidden_command(Path::new(locator)).arg(name).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first = stdout.lines().next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(first))
    }
}

/// 只取外部进程输出的第一行，避免把整段 stderr 塞进提示。
pub fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .chars()
        .take(180)
        .collect()
}
