//! 原生文件对话框（Windows 使用系统 IFileOpenDialog / IFileSaveDialog）。
//!
//! 这些函数是阻塞的，调用方需放到 `tokio::task::spawn_blocking` 中执行，
//! 避免阻塞 GPUI 主线程。

use std::path::PathBuf;

/// 支持导入的媒体扩展名。
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "webm", "m4v", "flv", "wmv", "mpg", "mpeg", "ts", "3gp", "mp3",
    "wav", "flac", "aac", "ogg", "m4a", "opus", "wma", "png", "jpg", "jpeg", "webp", "bmp", "gif",
    "tif", "tiff",
];

/// 选择媒体文件（可多选）。
pub fn pick_media_files() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title("导入素材")
        .add_filter("媒体文件", MEDIA_EXTENSIONS)
        .add_filter("所有文件", &["*"])
        .pick_files()
        .unwrap_or_default()
}

/// 选择要打开的 `.frametale` 项目文件。
pub fn pick_project_open() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("打开 FrameTale 项目")
        .add_filter("FrameTale 项目", &[crate::project::io::PROJECT_EXTENSION])
        .pick_file()
}

/// 选择项目保存位置。
pub fn pick_project_save(default_name: &str) -> Option<PathBuf> {
    let file_name = sanitize_file_name(default_name);
    let picked = rfd::FileDialog::new()
        .set_title("保存 FrameTale 项目")
        .add_filter("FrameTale 项目", &[crate::project::io::PROJECT_EXTENSION])
        .set_file_name(format!(
            "{file_name}.{ext}",
            ext = crate::project::io::PROJECT_EXTENSION
        ))
        .save_file()?;
    Some(ensure_extension(picked))
}

/// 去除文件名中的非法字符。
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "未命名项目".to_string()
    } else {
        trimmed
    }
}

/// 确保保存路径带有 `.frametale` 扩展名。
pub fn ensure_extension(path: PathBuf) -> PathBuf {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("frametale") => path,
        _ => {
            let mut os = path.into_os_string();
            os.push(".frametale");
            PathBuf::from(os)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_file_names() {
        assert_eq!(sanitize_file_name("我的项目"), "我的项目");
        assert_eq!(sanitize_file_name("a/b:c*d"), "a_b_c_d");
        assert_eq!(sanitize_file_name("   "), "未命名项目");
        assert_eq!(sanitize_file_name("..."), "未命名项目");
    }

    #[test]
    fn appends_extension_only_when_missing() {
        assert_eq!(
            ensure_extension(PathBuf::from("demo")),
            PathBuf::from("demo.frametale")
        );
        assert_eq!(
            ensure_extension(PathBuf::from("demo.frametale")),
            PathBuf::from("demo.frametale")
        );
        assert_eq!(
            ensure_extension(PathBuf::from("demo.FRAMETALE")),
            PathBuf::from("demo.FRAMETALE")
        );
    }
}
