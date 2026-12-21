//! 滤镜图构建：把渲染计划翻译成一个 ffmpeg `-filter_complex`。
//!
//! 画面：每个片段先统一帧率、按比例缩放并补边到输出画布，再把 PTS 平移到
//! 时间线位置，最后按「底层先、顶层后」的顺序叠加到黑色底图上。
//! 声音：每个片段统一采样率 / 声道 / 音量，按时间线位置延迟，最后求和并限幅。
//!
//! 这里只生成纯数据（输入参数 + 滤镜字符串），不启动进程，便于单元测试。

use std::path::PathBuf;

use uuid::Uuid;

use crate::engine::export::{ExportSettings, VideoEncoder};
use crate::engine::render_plan::RenderPlan;

/// 一个 ffmpeg 输入。
#[derive(Clone, Debug, PartialEq)]
pub struct InputSpec {
    pub path: PathBuf,
    pub seek_ms: i64,
    pub duration_ms: i64,
    pub is_image: bool,
}

/// 滤镜图结果。
#[derive(Clone, Debug, PartialEq)]
pub struct FilterGraph {
    pub inputs: Vec<InputSpec>,
    pub graph: String,
    pub has_audio: bool,
    /// 输出画面片段数（用于界面提示与测试）。
    pub video_clips: usize,
}

/// 构建滤镜图。
pub fn build(plan: &RenderPlan, settings: &ExportSettings) -> Result<FilterGraph, String> {
    if plan.video_clip_count() == 0 {
        return Err("时间线没有画面内容，无法导出 MP4 视频".to_string());
    }

    let fps = fps_number(settings.fps);
    let total = seconds(plan.duration_ms);
    let mut inputs: Vec<InputSpec> = Vec::new();
    let mut video_inputs: Vec<(Uuid, usize)> = Vec::new();
    let mut audio_input_indexes: Vec<usize> = Vec::new();
    let mut chains: Vec<String> = Vec::new();

    // 画面：每个片段一个输入 + 一条标准化链。
    for (_, clip) in plan.video_clips() {
        let index = inputs.len();
        inputs.push(InputSpec {
            path: clip.path.clone(),
            seek_ms: clip.source_in_ms,
            duration_ms: clip.duration_ms,
            is_image: clip.kind == crate::media::model::MediaKind::Image,
        });
        video_inputs.push((clip.clip_id, index));
        chains.push(format!(
            "[{index}:v]fps={fps},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p,setpts=PTS-STARTPTS,setpts=PTS+{start}/TB[v{index}]",
            w = settings.width,
            h = settings.height,
            start = seconds(clip.start_ms),
        ));
    }

    let video_index: std::collections::HashMap<Uuid, usize> = video_inputs.into_iter().collect();

    // 声音：优先复用视频片段的输入，避免同一条素材被打开两次。
    for source in &plan.audio {
        let index = source
            .linked_video_clip
            .and_then(|clip_id| video_index.get(&clip_id).copied());
        let index = match index {
            Some(index) => index,
            None => {
                let index = inputs.len();
                inputs.push(InputSpec {
                    path: source.clip.path.clone(),
                    seek_ms: source.clip.source_in_ms,
                    duration_ms: source.clip.duration_ms,
                    is_image: false,
                });
                index
            }
        };
        audio_input_indexes.push(index);
        chains.push(format!(
            "[{index}:a]aresample={rate},aformat=sample_fmts=fltp:channel_layouts={layout},volume={volume:.4},asetpts=PTS-STARTPTS,adelay={delay}|{delay}[a{index}]",
            rate = plan.sample_rate,
            layout = channel_layout(plan.channels),
            volume = source.clip.volume.clamp(0.0, 4.0),
            delay = source.clip.start_ms.max(0),
        ));
    }

    // 底图 + 逐层叠加。
    let mut video_chain_labels = Vec::new();
    for (_, clip) in plan.video_clips() {
        let index = video_index
            .get(&clip.clip_id)
            .copied()
            .expect("每个画面片段都有输入");
        let label = format!("v{index}");
        let output = format!("o{index}");
        let previous = video_chain_labels
            .last()
            .cloned()
            .unwrap_or_else(|| "base".to_string());
        chains.push(format!(
            "[{previous}][{label}]overlay=0:0:eof_action=pass:enable='between(t,{start},{end})'[{output}]",
            start = seconds(clip.start_ms),
            end = seconds(clip.end_ms()),
        ));
        video_chain_labels.push(output);
    }

    chains.insert(
        0,
        format!(
            "color=c=black:s={}x{}:r={fps}:d={total}[base]",
            settings.width, settings.height
        ),
    );

    let final_video = video_chain_labels
        .last()
        .cloned()
        .unwrap_or_else(|| "base".to_string());

    // 混音：求和后限幅，避免多轨叠加削波；再补齐 / 裁剪到时间线总时长。
    let has_audio = !audio_input_indexes.is_empty();
    if has_audio {
        let labels: Vec<String> = audio_input_indexes
            .iter()
            .map(|index| format!("[a{index}]"))
            .collect();
        chains.push(format!(
            "{inputs}amix=inputs={count}:duration=longest:normalize=0,alimiter=limit=0.95,apad=whole_dur={total},atrim=0:{total}[aout]",
            inputs = labels.join(""),
            count = audio_input_indexes.len(),
        ));
    }

    // 最后一层叠加的输出重命名为 vout，便于 -map。
    chains.push(format!("[{final_video}]null[vout]"));

    Ok(FilterGraph {
        inputs,
        graph: chains.join(";"),
        has_audio,
        video_clips: plan.video_clip_count(),
    })
}

/// 输出编码参数。
pub fn encoder_args(encoder: VideoEncoder, settings: &ExportSettings) -> Vec<String> {
    let bitrate = settings.bitrate_kbps.max(500);
    let gop = (settings.fps * 2.0).round().max(1.0) as u32;
    let mut args = vec![
        "-c:v".to_string(),
        encoder.ffmpeg_name().to_string(),
        "-b:v".to_string(),
        format!("{bitrate}k"),
        "-maxrate".to_string(),
        format!("{bitrate}k"),
        "-bufsize".to_string(),
        format!("{}k", bitrate * 2),
    ];

    match encoder {
        VideoEncoder::X264 => {
            args.extend(["-preset".to_string(), "medium".to_string()]);
            args.extend(["-pix_fmt".to_string(), "yuv420p".to_string()]);
        }
        VideoEncoder::Qsv => {
            // QSV 编码器原生输入为 nv12。
            args.extend(["-pix_fmt".to_string(), "nv12".to_string()]);
        }
        _ => {
            args.extend(["-pix_fmt".to_string(), "yuv420p".to_string()]);
        }
    }

    args.extend(["-g".to_string(), gop.to_string()]);
    args
}

/// 音频编码参数。
pub fn audio_args(plan: &RenderPlan) -> Vec<String> {
    vec![
        "-c:a".to_string(),
        "aac".to_string(),
        "-b:a".to_string(),
        "192k".to_string(),
        "-ar".to_string(),
        plan.sample_rate.to_string(),
        "-ac".to_string(),
        plan.channels.to_string(),
    ]
}

/// 秒数文本（保留毫秒精度）。
pub fn seconds(ms: i64) -> String {
    format!("{:.3}", ms.max(0) as f64 / 1000.0)
}

/// 帧率文本，整数帧率不带小数。
fn fps_number(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.001 {
        format!("{:.0}", fps)
    } else {
        format!("{fps:.3}")
    }
}

/// 声道布局名称。
fn channel_layout(channels: u32) -> &'static str {
    match channels {
        1 => "mono",
        2 => "stereo",
        6 => "5.1",
        _ => "stereo",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::render_plan::{AudioSource, PlanClip, RenderPlan, VideoLayer};
    use crate::media::model::MediaKind;

    fn clip(name: &str, start_ms: i64, duration_ms: i64, source_in_ms: i64) -> PlanClip {
        PlanClip {
            clip_id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(format!(r"D:\素材\{name}.mp4")),
            kind: MediaKind::Video,
            start_ms,
            duration_ms,
            source_in_ms,
            volume: 1.0,
        }
    }

    fn plan() -> RenderPlan {
        RenderPlan {
            sample_rate: 48_000,
            channels: 2,
            duration_ms: 9_000,
            layers: vec![VideoLayer {
                track_name: "V1 主视频".to_string(),
                clips: vec![clip("A", 0, 5_000, 500), clip("B", 5_000, 4_000, 1_500)],
            }],
            audio: Vec::new(),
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

    #[test]
    fn inputs_carry_in_out_points_and_images_are_flagged() {
        let mut plan = plan();
        plan.layers[0].clips[1].kind = MediaKind::Image;
        let graph = build(&plan, &settings()).unwrap();
        assert_eq!(graph.inputs.len(), 2);
        assert_eq!(graph.inputs[0].seek_ms, 500);
        assert_eq!(graph.inputs[0].duration_ms, 5_000);
        assert!(!graph.inputs[0].is_image);
        assert_eq!(graph.inputs[1].seek_ms, 1_500);
        assert!(graph.inputs[1].is_image);
        assert!(!graph.has_audio);
    }

    #[test]
    fn video_chain_scales_pads_and_offsets_each_clip() {
        let graph = build(&plan(), &settings()).unwrap();
        assert!(graph.graph.contains("scale=1920:1080"));
        assert!(graph.graph.contains("pad=1920:1080"));
        assert!(graph.graph.contains("setpts=PTS+0.000/TB"));
        assert!(graph.graph.contains("setpts=PTS+5.000/TB"));
        assert!(graph.graph.contains("enable='between(t,0.000,5.000)'"));
        assert!(graph.graph.contains("between(t,5.000,9.000)"));
        assert!(graph.graph.contains("[vout]"));
        assert!(graph
            .graph
            .starts_with("color=c=black:s=1920x1080:r=30:d=9.000[base]"));
    }

    #[test]
    fn audio_is_delayed_and_mixed_with_volume() {
        let mut plan = plan();
        let mut audio_clip = clip("A", 2_000, 3_000, 500);
        audio_clip.volume = 0.5;
        plan.audio.push(AudioSource {
            clip: audio_clip,
            linked_video_clip: Some(plan.layers[0].clips[0].clip_id),
        });
        let graph = build(&plan, &settings()).unwrap();
        // 复用视频片段输入，不新增输入
        assert_eq!(graph.inputs.len(), 2);
        assert!(graph.has_audio);
        assert!(graph.graph.contains("[0:a]"));
        assert!(graph.graph.contains("volume=0.5000"));
        assert!(graph.graph.contains("adelay=2000|2000"));
        assert!(graph.graph.contains("amix=inputs=1"));
        assert!(graph.graph.contains("alimiter"));
        assert!(graph.graph.contains("apad=whole_dur=9.000"));
    }

    #[test]
    fn separate_audio_input_is_created_for_audio_track_clips() {
        let mut plan = plan();
        let mut audio_clip = clip("音乐", 0, 9_000, 0);
        audio_clip.path = PathBuf::from(r"D:\素材\音乐.wav");
        plan.audio.push(AudioSource {
            clip: audio_clip,
            linked_video_clip: None,
        });
        let graph = build(&plan, &settings()).unwrap();
        assert_eq!(graph.inputs.len(), 3);
        assert_eq!(graph.inputs[2].path, PathBuf::from(r"D:\素材\音乐.wav"));
        assert!(graph.graph.contains("[2:a]"));
        assert!(graph.graph.contains("amix=inputs=1"));
    }

    #[test]
    fn audio_only_timeline_is_rejected() {
        let mut plan = plan();
        plan.layers.clear();
        let error = build(&plan, &settings()).unwrap_err();
        assert!(error.contains("没有画面"));
    }

    #[test]
    fn encoder_args_use_hardware_and_fallback_names() {
        let settings = settings();
        let nvenc = encoder_args(VideoEncoder::Nvenc, &settings).join(" ");
        assert!(nvenc.contains("h264_nvenc"));
        assert!(nvenc.contains("-b:v 12000k"));
        assert!(nvenc.contains("-maxrate 12000k"));
        assert!(nvenc.contains("-g 60"));

        let x264 = encoder_args(VideoEncoder::X264, &settings).join(" ");
        assert!(x264.contains("libx264"));
        assert!(x264.contains("-preset medium"));
        assert!(x264.contains("-pix_fmt yuv420p"));

        let qsv = encoder_args(VideoEncoder::Qsv, &settings).join(" ");
        assert!(qsv.contains("h264_qsv"));
        assert!(qsv.contains("-pix_fmt nv12"));
    }

    #[test]
    fn seconds_keep_millisecond_precision() {
        assert_eq!(seconds(0), "0.000");
        assert_eq!(seconds(1_500), "1.500");
        assert_eq!(seconds(13_000), "13.000");
    }
}
