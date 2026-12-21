//! 通用展示格式化。

use std::path::Path;

/// 将字节数格式化为便于阅读的大小。
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let bytes = bytes as f64;
    if bytes >= GB {
        format!("{:.2} GB", bytes / GB)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{bytes:.0} B")
    }
}

/// 帧率展示，整数帧率不带小数。
pub fn format_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{:.0} fps", fps)
    } else {
        format!("{fps:.2} fps")
    }
}

/// 分辨率展示。
pub fn format_resolution(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

/// 从路径中取文件名，取不到时退化为完整路径。
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// 文件扩展名（小写）。
pub fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn bytes_scale() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2_048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn fps_drops_trailing_zero() {
        assert_eq!(format_fps(30.0), "30 fps");
        assert_eq!(format_fps(29.97), "29.97 fps");
    }

    #[test]
    fn extension_is_lowercase() {
        let path = PathBuf::from("C:/clips/SeaSunset.MP4");
        assert_eq!(extension(&path).as_deref(), Some("mp4"));
        assert_eq!(file_name(&path), "SeaSunset.MP4");
    }
}
