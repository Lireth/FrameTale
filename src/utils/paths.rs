//! 路径与文件元信息工具。
//!
//! Windows 路径大小写不敏感，且可能包含中文；所有用于比较 / 缓存的键
//! 都经过 `normalize_key` 归一化，文件读写始终使用 `Path` / `PathBuf`，
//! 不做有损的字符串往返。

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// 归一化的路径键：分隔符统一为 `\`，并转为小写。
///
/// 仅用于相等性比较与缓存键，不能用于文件访问。
pub fn normalize_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// 文件的修改时间（Unix 毫秒），读取失败时为 0。
pub fn modified_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// 文件大小（字节），读取失败时为 0。
pub fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// 应用数据目录：`%LOCALAPPDATA%\FrameTale`，缺失时回退到用户目录。
pub fn local_app_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(dir).join("FrameTale");
    }
    fallback_home()
        .join("AppData")
        .join("Local")
        .join("FrameTale")
}

/// 漫游配置目录：`%APPDATA%\FrameTale`。
pub fn roaming_app_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("APPDATA") {
        return PathBuf::from(dir).join("FrameTale");
    }
    fallback_home()
        .join("AppData")
        .join("Roaming")
        .join("FrameTale")
}

fn fallback_home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_case_and_separator_insensitive() {
        let a = PathBuf::from(r"D:\Media\海边日落.MP4");
        let b = PathBuf::from("D:/Media/海边日落.mp4");
        assert_eq!(normalize_key(&a), normalize_key(&b));
    }

    #[test]
    fn missing_file_reports_zero() {
        let path = PathBuf::from(r"D:\definitely-not-exists\clip.mp4");
        assert_eq!(file_size(&path), 0);
        assert_eq!(modified_ms(&path), 0);
    }
}
