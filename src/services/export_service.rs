//! 导出业务流程：输出路径、文件对话框与编码器检测。

use std::path::{Path, PathBuf};

use crate::engine::export::hardware::{self, EncoderProbe};
use crate::engine::thumbnail::Ffmpeg;
use crate::project::model::Project;
use crate::project::persistence;

/// 项目默认的导出位置：已保存项目放在项目文件旁边，否则放到「文档/FrameTale」。
pub fn default_output_path(project: &Project) -> PathBuf {
    let dir = project
        .path
        .as_ref()
        .and_then(|path| path.parent())
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(persistence::default_project_dir);
    dir.join(format!("{}.mp4", sanitize_file_name(&project.name)))
}

/// 保证输出路径以 `.mp4` 结尾。
pub fn ensure_mp4_extension(path: PathBuf) -> PathBuf {
    match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("mp4") => path,
        _ => {
            let mut value = path.into_os_string();
            value.push(".mp4");
            PathBuf::from(value)
        }
    }
}

/// 弹出「导出视频」保存对话框（阻塞调用，需在后台线程执行）。
pub fn pick_output_path(default_name: &str, start_dir: &Path) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("导出视频")
        .add_filter("MP4 视频", &["mp4"])
        .set_file_name(format!("{default_name}.mp4"));
    if start_dir.is_dir() {
        dialog = dialog.set_directory(start_dir);
    }
    dialog.save_file().map(ensure_mp4_extension)
}

/// 检测可用的 H.264 编码器（真实编码验证，结果按 ffmpeg 路径缓存）。
pub fn detect_encoders(ffmpeg: Option<Ffmpeg>) -> Result<Vec<EncoderProbe>, String> {
    let ffmpeg = ffmpeg.ok_or_else(|| "未检测到 ffmpeg，无法导出".to_string())?;
    Ok(hardware::detect_cached(&ffmpeg))
}

/// 构建导出面板需要的时间线摘要。
///
/// 渲染计划的构建成本与片段数成正比（1 万片段约 0.4 秒），因此必须在后台执行：
/// 面板渲染时只读缓存，绝不每帧重算。
pub fn summarize(
    settings: &crate::project::model::ProjectSettings,
    media: &crate::media::model::MediaLibrary,
    timeline: &crate::timeline::model::Timeline,
    edit_seq: u64,
) -> crate::core::state::ExportSummary {
    match crate::engine::render_plan::build(settings, media, timeline) {
        Ok(plan) => crate::core::state::ExportSummary {
            edit_seq,
            layers: plan
                .layers
                .iter()
                .map(|layer| format!("{}({})", layer.track_name, layer.clips.len()))
                .collect::<Vec<_>>()
                .join(" · "),
            audio_segments: plan.audio.len(),
            duration_ms: plan.duration_ms,
            error: None,
        },
        Err(error) => crate::core::state::ExportSummary {
            edit_seq,
            layers: String::new(),
            audio_segments: 0,
            duration_ms: timeline.content_duration_ms(),
            error: Some(error),
        },
    }
}

/// 清理文件名中的 Windows 非法字符。
pub fn sanitize_file_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|ch| match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => ch,
        })
        .collect();
    let trimmed = sanitized.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "FrameTale 导出".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_is_added_once() {
        assert_eq!(
            ensure_mp4_extension(PathBuf::from(r"D:\导出\成片.MP4")),
            PathBuf::from(r"D:\导出\成片.MP4")
        );
        assert_eq!(
            ensure_mp4_extension(PathBuf::from(r"D:\导出\成片")),
            PathBuf::from(r"D:\导出\成片.mp4")
        );
    }

    #[test]
    fn invalid_file_name_characters_are_replaced() {
        assert_eq!(sanitize_file_name(r#"海边:日落/第1集"#), "海边_日落_第1集");
        assert_eq!(sanitize_file_name("   "), "FrameTale 导出");
        assert_eq!(sanitize_file_name("..."), "FrameTale 导出");
    }

    #[test]
    fn default_output_sits_next_to_project() {
        let mut project = Project::new("测试项目");
        assert!(default_output_path(&project)
            .to_string_lossy()
            .ends_with("测试项目.mp4"));

        project.path = Some(PathBuf::from(r"D:\剪辑\测试项目.frametale"));
        assert_eq!(
            default_output_path(&project),
            PathBuf::from(r"D:\剪辑\测试项目.mp4")
        );
    }
}
