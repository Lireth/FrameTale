//! 导出结果校验。
//!
//! 编码完成不等于导出正确：文件可能缺少音频流、分辨率被编码器悄悄改掉、
//! 帧率或时长与时间线不一致。这里用 ffprobe 读取真实产物，逐项比对渲染计划，
//! 校验不通过时如实报告，不把「文件已生成」当成「导出成功」。

use std::path::Path;

use crate::engine::export::ExportSettings;
use crate::engine::probe::{Ffprobe, ProbeData};
use crate::engine::render_plan::RenderPlan;

/// 单项校验结果。
#[derive(Clone, Debug)]
pub struct VerifyItem {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

impl VerifyItem {
    /// 通过项。
    pub fn pass(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ok: true,
            detail: detail.into(),
        }
    }

    /// 失败项。
    pub fn fail(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ok: false,
            detail: detail.into(),
        }
    }
}

/// 校验报告。
#[derive(Clone, Debug)]
pub struct VerifyReport {
    /// 是否真的执行了流校验（未检测到 ffprobe 时为 `false`）。
    pub verified: bool,
    pub items: Vec<VerifyItem>,
}

impl VerifyReport {
    /// 全部通过（且确实执行了校验）。
    pub fn ok(&self) -> bool {
        self.verified && self.items.iter().all(|item| item.ok)
    }

    /// 未通过的项数。
    pub fn failure_count(&self) -> usize {
        self.items.iter().filter(|item| !item.ok).count()
    }
}

/// 用 ffprobe 校验导出产物。
pub fn verify(
    ffprobe: Option<&Ffprobe>,
    path: &Path,
    plan: &RenderPlan,
    settings: &ExportSettings,
) -> VerifyReport {
    let file_size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let mut items = vec![if path.is_file() && file_size > 0 {
        VerifyItem::pass("输出文件", format!("{file_size} 字节"))
    } else {
        VerifyItem::fail("输出文件", "文件不存在或为空")
    }];

    let Some(ffprobe) = ffprobe else {
        return VerifyReport {
            verified: false,
            items,
        };
    };

    if !path.is_file() {
        return VerifyReport {
            verified: true,
            items,
        };
    }

    match ffprobe.probe(path) {
        Ok(data) => {
            items.extend(evaluate(plan, settings, &data, file_size));
            VerifyReport {
                verified: true,
                items,
            }
        }
        Err(error) => {
            items.push(VerifyItem::fail("文件可读取", error));
            VerifyReport {
                verified: true,
                items,
            }
        }
    }
}

/// 依据 ffprobe 数据逐项比对（纯函数，便于测试）。
pub fn evaluate(
    plan: &RenderPlan,
    settings: &ExportSettings,
    data: &ProbeData,
    file_size: u64,
) -> Vec<VerifyItem> {
    let mut items = Vec::new();

    items.push(if file_size > 1024 {
        VerifyItem::pass("文件大小", format!("{file_size} 字节"))
    } else {
        VerifyItem::fail("文件大小", "输出文件过小，可能没有写入有效数据")
    });

    items.push(match data.video_codec.as_deref() {
        Some("h264") => VerifyItem::pass("视频流", "H.264"),
        Some(codec) => VerifyItem::fail("视频流", format!("编码为 {codec}，期望 H.264")),
        None => VerifyItem::fail("视频流", "缺少视频流"),
    });

    if plan.has_audio() {
        items.push(match data.audio_codec.as_deref() {
            Some("aac") => VerifyItem::pass("音频流", "AAC"),
            Some(codec) => VerifyItem::fail("音频流", format!("编码为 {codec}，期望 AAC")),
            None => VerifyItem::fail("音频流", "时间线包含音频，但输出缺少音频流"),
        });

        items.push(match (data.sample_rate, data.channels) {
            (Some(rate), Some(channels))
                if rate == plan.sample_rate && channels == plan.channels =>
            {
                VerifyItem::pass("音频参数", format!("{rate} Hz · {channels} 声道"))
            }
            (Some(rate), Some(channels)) => VerifyItem::fail(
                "音频参数",
                format!(
                    "{rate} Hz · {channels} 声道，期望 {} Hz · {} 声道",
                    plan.sample_rate, plan.channels
                ),
            ),
            _ => VerifyItem::fail("音频参数", "无法读取采样率或声道数"),
        });
    } else {
        items.push(if data.audio_codec.is_some() {
            VerifyItem::fail("音频流", "时间线没有音频，输出却包含音频流")
        } else {
            VerifyItem::pass("音频流", "时间线没有音频，输出为纯视频")
        });
    }

    items.push(match (data.width, data.height) {
        (Some(width), Some(height)) if width == settings.width && height == settings.height => {
            VerifyItem::pass("分辨率", format!("{width} × {height}"))
        }
        (Some(width), Some(height)) => VerifyItem::fail(
            "分辨率",
            format!(
                "{width} × {height}，期望 {} × {}",
                settings.width, settings.height
            ),
        ),
        _ => VerifyItem::fail("分辨率", "无法读取视频分辨率"),
    });

    items.push(match data.fps {
        Some(fps) if (fps - settings.fps).abs() <= 0.02 => {
            VerifyItem::pass("帧率", format!("{fps:.3} fps"))
        }
        Some(fps) => VerifyItem::fail(
            "帧率",
            format!("{fps:.3} fps，期望 {:.3} fps", settings.fps),
        ),
        None => VerifyItem::fail("帧率", "无法读取帧率"),
    });

    let tolerance_ms = (2_000.0 / settings.fps).ceil() as i64 + 50;
    items.push(match data.duration_ms {
        Some(duration) if (duration - plan.duration_ms).abs() <= tolerance_ms => {
            VerifyItem::pass("时长", format!("{} ms", duration))
        }
        Some(duration) => VerifyItem::fail(
            "时长",
            format!(
                "{} ms，期望 {} ms（容差 {tolerance_ms} ms）",
                duration, plan.duration_ms
            ),
        ),
        None => VerifyItem::fail("时长", "无法读取输出时长"),
    });

    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render_plan::{PlanClip, RenderPlan, VideoLayer};
    use crate::media::model::MediaKind;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn plan(has_audio: bool) -> RenderPlan {
        let clip = PlanClip {
            clip_id: Uuid::new_v4(),
            name: "A".to_string(),
            path: PathBuf::from("A.mp4"),
            kind: MediaKind::Video,
            start_ms: 0,
            duration_ms: 13_000,
            source_in_ms: 0,
            volume: 1.0,
        };
        RenderPlan {
            sample_rate: 48_000,
            channels: 2,
            duration_ms: 13_000,
            layers: vec![VideoLayer {
                track_name: "V1".to_string(),
                clips: vec![clip.clone()],
            }],
            audio: if has_audio {
                vec![crate::engine::render_plan::AudioSource {
                    clip,
                    linked_video_clip: None,
                }]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        }
    }

    fn settings() -> ExportSettings {
        ExportSettings {
            width: 1920,
            height: 1080,
            fps: 30.0,
            bitrate_kbps: 12_000,
            prefer_hardware: true,
        }
    }

    fn good_data() -> ProbeData {
        ProbeData {
            kind: Some(MediaKind::Video),
            duration_ms: Some(13_000),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            sample_rate: Some(48_000),
            channels: Some(2),
        }
    }

    #[test]
    fn valid_output_passes_every_check() {
        let plan = plan(true);
        let items = evaluate(&plan, &settings(), &good_data(), 5_000_000);
        assert!(items.iter().all(|item| item.ok), "{items:?}");
    }

    #[test]
    fn wrong_resolution_is_reported() {
        let mut data = good_data();
        data.width = Some(1280);
        let items = evaluate(&plan(true), &settings(), &data, 5_000_000);
        let item = items.iter().find(|item| item.label == "分辨率").unwrap();
        assert!(!item.ok);
        assert!(item.detail.contains("1280"));
    }

    #[test]
    fn wrong_frame_rate_is_reported() {
        let mut data = good_data();
        data.fps = Some(29.97);
        let items = evaluate(&plan(true), &settings(), &data, 5_000_000);
        assert!(items.iter().any(|item| item.label == "帧率" && !item.ok));
    }

    #[test]
    fn duration_mismatch_beyond_tolerance_is_reported() {
        let mut data = good_data();
        data.duration_ms = Some(13_500);
        let items = evaluate(&plan(true), &settings(), &data, 5_000_000);
        assert!(items.iter().any(|item| item.label == "时长" && !item.ok));

        data.duration_ms = Some(13_050);
        let items = evaluate(&plan(true), &settings(), &data, 5_000_000);
        assert!(items.iter().all(|item| item.label != "时长" || item.ok));
    }

    #[test]
    fn missing_audio_when_timeline_has_audio_is_reported() {
        let mut data = good_data();
        data.audio_codec = None;
        let items = evaluate(&plan(true), &settings(), &data, 5_000_000);
        assert!(items.iter().any(|item| item.label == "音频流" && !item.ok));
    }

    #[test]
    fn video_only_timeline_accepts_missing_audio() {
        let mut data = good_data();
        data.audio_codec = None;
        data.sample_rate = None;
        data.channels = None;
        let items = evaluate(&plan(false), &settings(), &data, 5_000_000);
        assert!(items.iter().all(|item| item.ok), "{items:?}");
    }

    #[test]
    fn video_only_timeline_rejects_unexpected_audio() {
        let items = evaluate(&plan(false), &settings(), &good_data(), 5_000_000);
        assert!(items.iter().any(|item| item.label == "音频流" && !item.ok));
    }

    #[test]
    fn report_requires_actual_verification() {
        let report = VerifyReport {
            verified: false,
            items: vec![VerifyItem::pass("输出文件", "ok")],
        };
        assert!(!report.ok());
    }
}
