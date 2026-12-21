//! 视频导出管线。
//!
//! 导出严格按 `engine::render_plan` 生成的时间线语义执行：每个片段的入点、出点、
//! 时间线位置与音量都来自项目数据，预览与导出共用同一套换算。
//!
//! 编码器优先使用硬件（NVENC → AMF → QSV），硬件初始化失败时自动回退
//! `libx264`；导出完成后用 ffprobe 校验文件、画面、声音、分辨率、帧率与时长。

pub mod filter;
pub mod hardware;
pub mod job;
pub mod progress;
pub mod verify;

use std::path::PathBuf;

#[cfg(test)]
use crate::media::model::MediaLibrary;
use crate::project::model::ProjectSettings;
#[cfg(test)]
use crate::timeline::model::Timeline;

/// 导出分辨率档位（短边像素，保持 16:9）。
pub const RESOLUTION_PRESETS: [u32; 3] = [720, 1080, 2160];

/// 导出帧率档位。
pub const FPS_PRESETS: [f64; 5] = [24.0, 25.0, 30.0, 50.0, 60.0];

/// 视频码率档位（kbps）。
pub const BITRATE_PRESETS: [(u32, &str); 5] = [
    (4_000, "4 Mbps"),
    (8_000, "8 Mbps"),
    (12_000, "12 Mbps"),
    (20_000, "20 Mbps"),
    (35_000, "35 Mbps"),
];

/// 可用的 H.264 编码器。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoEncoder {
    Nvenc,
    Amf,
    Qsv,
    X264,
}

impl VideoEncoder {
    /// 硬件编码器（按优先级）。
    pub const HARDWARE: [VideoEncoder; 3] =
        [VideoEncoder::Nvenc, VideoEncoder::Amf, VideoEncoder::Qsv];

    /// 全部候选编码器（硬件优先，最后软件兜底）。
    pub const ALL: [VideoEncoder; 4] = [
        VideoEncoder::Nvenc,
        VideoEncoder::Amf,
        VideoEncoder::Qsv,
        VideoEncoder::X264,
    ];

    /// ffmpeg 中的编码器名。
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            VideoEncoder::Nvenc => "h264_nvenc",
            VideoEncoder::Amf => "h264_amf",
            VideoEncoder::Qsv => "h264_qsv",
            VideoEncoder::X264 => "libx264",
        }
    }

    /// 界面展示名。
    pub fn label(self) -> &'static str {
        match self {
            VideoEncoder::Nvenc => "NVIDIA NVENC",
            VideoEncoder::Amf => "AMD AMF",
            VideoEncoder::Qsv => "Intel QSV",
            VideoEncoder::X264 => "libx264（软件）",
        }
    }

    /// 是否为硬件编码器。
    pub fn is_hardware(self) -> bool {
        self != VideoEncoder::X264
    }
}

/// 导出参数。
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bitrate_kbps: u32,
    /// 优先尝试硬件编码；失败时仍会回退软件编码。
    pub prefer_hardware: bool,
}

impl ExportSettings {
    /// 依据项目参数给出默认导出设置。
    pub fn for_project(settings: &ProjectSettings) -> Self {
        let portrait = settings.height > settings.width;
        let short_edge = settings.width.min(settings.height);
        let short_edge = if short_edge <= 720 {
            720
        } else if short_edge <= 1080 {
            1080
        } else {
            2160
        };
        let (width, height) = preset_dims(short_edge, portrait);
        let fps = FPS_PRESETS
            .iter()
            .copied()
            .find(|fps| (fps - settings.fps).abs() < 0.01)
            .unwrap_or(30.0);
        Self {
            width,
            height,
            fps,
            bitrate_kbps: default_bitrate_kbps(short_edge),
            prefer_hardware: true,
        }
    }

    /// 校验参数的合法性。
    pub fn validate(&self) -> Result<(), String> {
        if !(16..=7680).contains(&self.width) || !(16..=4320).contains(&self.height) {
            return Err("导出分辨率需在 16–7680 × 16–4320 之间".to_string());
        }
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return Err("H.264 要求输出宽高为偶数".to_string());
        }
        if !self.fps.is_finite() || !(1.0..=240.0).contains(&self.fps) {
            return Err("导出帧率需在 1–240 fps 之间".to_string());
        }
        if !(500..=100_000).contains(&self.bitrate_kbps) {
            return Err("视频码率需在 500–100000 kbps 之间".to_string());
        }
        Ok(())
    }

    /// 分辨率标签。
    pub fn resolution_label(&self) -> String {
        format!("{} × {}", self.width, self.height)
    }

    /// 预估文件大小（字节），按视频码率 + 音频 192 kbps 估算。
    pub fn estimated_size_bytes(&self, duration_ms: i64) -> u64 {
        let seconds = (duration_ms.max(0) as f64 / 1000.0).ceil();
        let bits_per_second = (self.bitrate_kbps as f64 + 192.0) * 1000.0;
        (seconds * bits_per_second / 8.0) as u64
    }

    /// 选择分辨率档位（保持项目横竖屏方向）。
    pub fn apply_short_edge(&mut self, short_edge: u32) {
        let portrait = self.height > self.width;
        let (width, height) = preset_dims(short_edge, portrait);
        self.width = width;
        self.height = height;
    }
}

/// 由短边档位计算 16:9 的实际宽高。
pub fn preset_dims(short_edge: u32, portrait: bool) -> (u32, u32) {
    let long_edge = short_edge * 16 / 9;
    if portrait {
        (short_edge, long_edge)
    } else {
        (long_edge, short_edge)
    }
}

/// 分辨率档位对应的默认码率。
fn default_bitrate_kbps(short_edge: u32) -> u32 {
    match short_edge {
        0..=720 => 5_000,
        721..=1080 => 12_000,
        _ => 35_000,
    }
}

/// 导出任务阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportStage {
    Preparing,
    Encoding,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl ExportStage {
    /// 中文标签。
    pub fn label(self) -> &'static str {
        match self {
            ExportStage::Preparing => "准备中",
            ExportStage::Encoding => "编码中",
            ExportStage::Verifying => "校验中",
            ExportStage::Completed => "已完成",
            ExportStage::Failed => "失败",
            ExportStage::Cancelled => "已取消",
        }
    }

    /// 是否已经结束。
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            ExportStage::Completed | ExportStage::Failed | ExportStage::Cancelled
        )
    }
}

/// 导出进度快照。
#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub stage: ExportStage,
    /// 已处理时长（毫秒）。
    pub processed_ms: i64,
    /// 总时长（毫秒）。
    pub total_ms: i64,
    pub frame: u64,
    pub fps: f64,
    pub speed: f64,
    pub encoder: Option<VideoEncoder>,
    pub message: String,
}

impl Default for ExportProgress {
    fn default() -> Self {
        Self {
            stage: ExportStage::Preparing,
            processed_ms: 0,
            total_ms: 0,
            frame: 0,
            fps: 0.0,
            speed: 0.0,
            encoder: None,
            message: String::new(),
        }
    }
}

impl ExportProgress {
    /// 完成比例（0..=1）。
    pub fn fraction(&self) -> f32 {
        if self.total_ms <= 0 {
            return 0.0;
        }
        (self.processed_ms as f32 / self.total_ms as f32).clamp(0.0, 1.0)
    }
}

/// 一次导出的完整结果。
#[derive(Clone, Debug)]
pub struct ExportReport {
    pub output: PathBuf,
    pub encoder: VideoEncoder,
    pub used_fallback: bool,
    pub fallback_reason: Option<String>,
    pub duration_ms: i64,
    pub file_size: u64,
    pub elapsed_ms: u64,
    pub verify: verify::VerifyReport,
    pub warnings: Vec<String>,
}

impl ExportReport {
    /// 导出与校验是否全部通过。
    pub fn ok(&self) -> bool {
        self.verify.ok()
    }
}

/// 不进入 UI 的底层导出入口：仅供直达引擎的验收测试使用。
///
/// 同步执行完整流程（编码 → 校验），返回最终事件序列里的结果。
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn run_blocking(
    ffmpeg: &crate::engine::thumbnail::Ffmpeg,
    ffprobe: Option<&crate::engine::probe::Ffprobe>,
    settings: &ProjectSettings,
    media: &MediaLibrary,
    timeline: &Timeline,
    export_settings: &ExportSettings,
    output: PathBuf,
    allow_overwrite: bool,
) -> Result<ExportReport, String> {
    let plan = crate::engine::render_plan::build(settings, media, timeline)?;
    let request = job::ExportRequest {
        plan,
        settings: export_settings.clone(),
        output,
        allow_overwrite,
        probes: hardware::detect_cached(ffmpeg),
    };
    let job = job::start(ffmpeg.clone(), ffprobe.cloned(), request)?;
    job.wait_blocking()
}
