//! 时间线渲染计划。
//!
//! 这里把「项目数据」翻译成「媒体处理任务」，是预览与导出共用的唯一语义来源：
//!
//! - 画面：叠加轨道在最上层，主视频轨道在下层；轨道数组顺序即自上而下的顺序，
//!   因此渲染层级为数组顺序的逆序（底层先画）。
//! - 声音：所有未静音轨道上的片段参与混音；视频片段默认自带音频，
//!   执行「音视频分离」后由音频轨道上的独立片段承载。
//! - 时间：片段在时间线上的位置是 `start_ms`，占用时长是 `duration_ms`，
//!   对应源素材区间 `[source_in_ms, source_in_ms + duration_ms)`。
//!
//! 预览只显示最上层可见画面（GPU 合成的完整多轨预览尚未接入），
//! 但取哪一层、取源素材哪一时刻，与导出使用完全相同的规则。

use std::path::PathBuf;

use uuid::Uuid;

use crate::media::model::{MediaKind, MediaLibrary};
use crate::project::model::ProjectSettings;
use crate::timeline::model::{Clip, Timeline, Track, TrackKind};

/// 渲染计划中的一个片段（画面或声音）。
#[derive(Clone, Debug)]
pub struct PlanClip {
    pub clip_id: Uuid,
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    /// 时间线上的起始位置。
    pub start_ms: i64,
    /// 时间线上的持续时长。
    pub duration_ms: i64,
    /// 源素材入点。
    pub source_in_ms: i64,
    /// 音量倍率。
    pub volume: f32,
}

impl PlanClip {
    /// 时间线上的结束时间。
    pub fn end_ms(&self) -> i64 {
        self.start_ms + self.duration_ms
    }
}

/// 一层画面（一条视频类轨道）。
#[derive(Clone, Debug)]
pub struct VideoLayer {
    pub track_name: String,
    pub clips: Vec<PlanClip>,
}

/// 一段参与混音的音频。
#[derive(Clone, Debug)]
pub struct AudioSource {
    pub clip: PlanClip,
    /// 与某个视频片段共用同一个输入（同一条素材、同一个入点），避免重复解码。
    pub linked_video_clip: Option<Uuid>,
}

/// 完整的渲染计划。
#[derive(Clone, Debug)]
pub struct RenderPlan {
    pub sample_rate: u32,
    pub channels: u32,
    /// 输出总时长（时间线内容时长）。
    pub duration_ms: i64,
    /// 画面层，底层在前、顶层在后。
    pub layers: Vec<VideoLayer>,
    /// 参与混音的音频段。
    pub audio: Vec<AudioSource>,
    /// 不影响导出执行、但需要如实告知的问题。
    pub warnings: Vec<String>,
}

impl RenderPlan {
    /// 画面片段总数。
    pub fn video_clip_count(&self) -> usize {
        self.layers.iter().map(|layer| layer.clips.len()).sum()
    }

    /// 是否存在音频。
    pub fn has_audio(&self) -> bool {
        !self.audio.is_empty()
    }

    /// 按「底层先、顶层后」的顺序遍历画面片段。
    pub fn video_clips(&self) -> impl Iterator<Item = (&VideoLayer, &PlanClip)> {
        self.layers
            .iter()
            .flat_map(|layer| layer.clips.iter().map(move |clip| (layer, clip)))
    }
}

/// 依据项目参数、媒体库与时间线生成渲染计划。
///
/// 返回 `Err` 时携带的是无法导出的真实原因（素材缺失、占位素材、时间线为空等），
/// 不做任何静默跳过。
pub fn build(
    settings: &ProjectSettings,
    media: &MediaLibrary,
    timeline: &Timeline,
) -> Result<RenderPlan, String> {
    let duration_ms = timeline.content_duration_ms();
    if duration_ms <= 0 {
        return Err("时间线为空：请先把素材拖入时间线".to_string());
    }

    let mut warnings = Vec::new();
    let mut layers: Vec<VideoLayer> = Vec::new();
    let mut audio: Vec<AudioSource> = Vec::new();

    // 画面层：轨道数组自上而下，渲染时需要反过来（底层先画）。
    for track in timeline
        .tracks
        .iter()
        .filter(|track| track.is_video_like())
        .rev()
    {
        let mut layer_clips = Vec::new();
        for clip in &track.clips {
            let asset = resolve_asset(media, clip, track)?;
            if clip.kind == MediaKind::Audio {
                continue;
            }
            let plan_clip = plan_clip(clip, asset, &mut warnings);
            if !track.hidden {
                layer_clips.push(plan_clip);
            }
        }
        if !layer_clips.is_empty() {
            layers.push(VideoLayer {
                track_name: track.name.clone(),
                clips: layer_clips,
            });
        }
    }

    // 声音：视频类轨道上的内嵌音频（隐藏只影响画面，不影响声音）。
    for track in timeline.tracks.iter().filter(|track| track.is_video_like()) {
        if track.muted {
            continue;
        }
        for clip in &track.clips {
            let asset = resolve_asset(media, clip, track)?;
            let plan_clip = plan_clip(clip, asset, &mut warnings);
            if clip.kind == MediaKind::Image || !clip.audio_enabled {
                continue;
            }
            if asset.audio_codec.is_none() {
                warnings.push(format!(
                    "「{}」没有可确认的音频流，已按无音频处理",
                    clip.name
                ));
                continue;
            }
            audio.push(AudioSource {
                clip: plan_clip,
                linked_video_clip: Some(clip.id),
            });
        }
    }

    // 声音：音频轨道上的独立片段。
    for track in timeline
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Audio)
    {
        if track.muted {
            continue;
        }
        for clip in &track.clips {
            let asset = resolve_asset(media, clip, track)?;
            let plan_clip = plan_clip(clip, asset, &mut warnings);
            audio.push(AudioSource {
                clip: plan_clip,
                linked_video_clip: None,
            });
        }
    }

    if layers.is_empty() && audio.is_empty() {
        return Err("时间线没有可导出的内容".to_string());
    }

    Ok(RenderPlan {
        sample_rate: settings.sample_rate,
        channels: settings.channels,
        duration_ms,
        layers,
        audio,
        warnings,
    })
}

fn plan_clip(
    clip: &Clip,
    asset: &crate::media::model::MediaAsset,
    warnings: &mut Vec<String>,
) -> PlanClip {
    if let Some(total) = asset.duration_ms {
        if clip.kind != MediaKind::Image && clip.source_out_ms() > total + 50 {
            warnings.push(format!(
                "「{}」的出点超出源素材时长，将按可用片段导出",
                clip.name
            ));
        }
    }

    PlanClip {
        clip_id: clip.id,
        name: clip.name.clone(),
        path: asset.path.clone(),
        kind: clip.kind,
        start_ms: clip.start_ms,
        duration_ms: clip.duration_ms,
        source_in_ms: clip.source_in_ms,
        volume: clip.volume,
    }
}

/// 校验并取出片段引用的素材。
fn resolve_asset<'a>(
    media: &'a MediaLibrary,
    clip: &Clip,
    track: &Track,
) -> Result<&'a crate::media::model::MediaAsset, String> {
    let asset_id = clip
        .asset_id
        .ok_or_else(|| format!("「{}」没有关联素材，无法导出", clip.name))?;
    let asset = media
        .find(asset_id)
        .ok_or_else(|| format!("「{}」引用的素材已不在媒体库中", clip.name))?;
    if asset.path.as_os_str().is_empty() {
        return Err(format!(
            "「{}」是示例占位素材，没有本地文件，无法导出",
            clip.name
        ));
    }
    if asset.missing || !asset.file_exists() {
        return Err(format!(
            "素材源文件缺失：{}（轨道 {}）",
            asset.name, track.name
        ));
    }
    if clip.duration_ms <= 0 {
        return Err(format!("「{}」的时长为 0，无法导出", clip.name));
    }
    Ok(asset)
}

/// 自上而下遍历可见画面轨道（不含隐藏轨道）。
pub fn visual_tracks_top_down(timeline: &Timeline) -> impl Iterator<Item = &Track> {
    timeline
        .tracks
        .iter()
        .filter(|track| track.is_video_like() && !track.hidden)
}

/// 播放头处最上层的可见画面片段。
///
/// 这是预览取帧的唯一入口：轨道数组中最靠前的画面轨道即最上层，
/// 与导出时叠加顺序（逆序绘制）一致。
pub fn top_visual_clip<'a>(
    timeline: &'a Timeline,
    _media: &MediaLibrary,
    ms: i64,
) -> Option<(&'a Track, &'a Clip)> {
    visual_tracks_top_down(timeline).find_map(|track| {
        track
            .clips
            .iter()
            .find(|clip| clip.contains_ms(ms))
            .map(|clip| (track, clip))
    })
}

/// 片段内某一时间线时刻对应的源素材时间。
///
/// 预览与导出都通过这里换算，保证入点、位置语义只有一份实现。
pub fn source_time_at(clip: &Clip, timeline_ms: i64) -> i64 {
    if clip.kind == MediaKind::Image {
        0
    } else {
        (clip.source_in_ms + (timeline_ms - clip.start_ms)).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::model::{MediaAsset, MediaLibrary};
    use crate::project::model::ProjectSettings;
    use crate::timeline::model::Timeline;
    use std::path::PathBuf;

    fn temp_file(tag: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("frametale-plan-{tag}-{}.mp4", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"stub").expect("写入临时文件");
        path
    }

    fn asset(name: &str, kind: MediaKind, path: PathBuf, audio: bool) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path,
            kind,
            duration_ms: Some(20_000),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: if kind == MediaKind::Audio {
                None
            } else {
                Some("h264".into())
            },
            audio_codec: if audio { Some("aac".into()) } else { None },
            sample_rate: Some(48_000),
            channels: Some(2),
            file_size: 4,
            source_modified_ms: 1,
            imported_at_ms: 1,
            missing: false,
            thumbnail: None,
            note: None,
        }
    }

    fn project(video_count: usize) -> (MediaLibrary, Timeline, ProjectSettings, Vec<Uuid>) {
        let mut media = MediaLibrary::new();
        let mut ids = Vec::new();
        for index in 0..video_count {
            let item = asset(
                &format!("素材{index}.mp4"),
                MediaKind::Video,
                temp_file(&format!("v{index}")),
                true,
            );
            ids.push(item.id);
            media.add_all([item]);
        }
        (
            media,
            Timeline::new_default(),
            ProjectSettings::default(),
            ids,
        )
    }

    #[test]
    fn single_track_clips_keep_order_and_duration() {
        let (media, mut timeline, settings, ids) = project(2);
        timeline.tracks[1].clips.push(Clip::new(
            "第一段",
            MediaKind::Video,
            0,
            5_000,
            Some(ids[0]),
            false,
        ));
        timeline.tracks[1].clips.push(Clip::new(
            "第二段",
            MediaKind::Video,
            5_000,
            4_000,
            Some(ids[1]),
            false,
        ));

        let plan = build(&settings, &media, &timeline).expect("应能生成计划");
        assert_eq!(plan.duration_ms, 9_000);
        assert_eq!(plan.video_clip_count(), 2);
        assert!(plan.has_audio());
        let names: Vec<_> = plan
            .video_clips()
            .map(|(_, clip)| clip.name.as_str())
            .collect();
        assert_eq!(names, vec!["第一段", "第二段"]);

        // 清理临时文件
        for asset in &media.assets {
            let _ = std::fs::remove_file(&asset.path);
        }
    }

    #[test]
    fn layers_are_bottom_to_top_and_hidden_track_is_skipped() {
        let (media, mut timeline, settings, ids) = project(1);
        // V2 叠加（数组第 0 条）在上层，V1 主视频在下层
        timeline.tracks[0].clips.push(Clip::new(
            "叠加",
            MediaKind::Video,
            0,
            3_000,
            Some(ids[0]),
            false,
        ));
        timeline.tracks[1].clips.push(Clip::new(
            "主视频",
            MediaKind::Video,
            0,
            5_000,
            Some(ids[0]),
            false,
        ));

        let plan = build(&settings, &media, &timeline).unwrap();
        assert_eq!(plan.layers.len(), 2);
        assert_eq!(plan.layers[0].track_name, "V1 主视频");
        assert_eq!(plan.layers[1].track_name, "V2 叠加");

        let (top_track, top_clip) =
            top_visual_clip(&timeline, &media, 1_000).expect("应有最上层画面");
        assert_eq!(top_track.name, "V2 叠加");
        assert_eq!(top_clip.name, "叠加");

        timeline.tracks[0].hidden = true;
        let plan = build(&settings, &media, &timeline).unwrap();
        assert_eq!(plan.layers.len(), 1);
        assert_eq!(plan.layers[0].track_name, "V1 主视频");

        let _ = std::fs::remove_file(&media.assets[0].path);
    }

    #[test]
    fn audio_mixes_tracks_and_respects_mute_and_volume() {
        let (mut media, mut timeline, settings, ids) = project(1);
        let audio_asset = asset("音乐.wav", MediaKind::Audio, temp_file("music"), true);
        let music_id = audio_asset.id;
        let music_path = audio_asset.path.clone();
        media.add_all([audio_asset]);

        let mut video_clip = Clip::new("视频", MediaKind::Video, 0, 5_000, Some(ids[0]), false);
        video_clip.volume = 0.5;
        timeline.tracks[1].clips.push(video_clip);
        timeline.tracks[2].clips.push(Clip::new(
            "音乐",
            MediaKind::Audio,
            1_000,
            3_000,
            Some(music_id),
            false,
        ));

        let plan = build(&settings, &media, &timeline).unwrap();
        assert_eq!(plan.audio.len(), 2);
        let video_audio = plan
            .audio
            .iter()
            .find(|source| source.clip.name == "视频")
            .unwrap();
        assert_eq!(video_audio.clip.volume, 0.5);
        assert_eq!(video_audio.clip.start_ms, 0);
        assert!(video_audio.linked_video_clip.is_some());

        timeline.tracks[2].muted = true;
        let plan = build(&settings, &media, &timeline).unwrap();
        assert_eq!(plan.audio.len(), 1);

        timeline.tracks[1].muted = true;
        let plan = build(&settings, &media, &timeline).unwrap();
        assert!(!plan.has_audio());

        let _ = std::fs::remove_file(&media.assets[0].path);
        let _ = std::fs::remove_file(&music_path);
    }

    #[test]
    fn disabled_audio_is_not_mixed() {
        let (media, mut timeline, settings, ids) = project(1);
        let mut clip = Clip::new("视频", MediaKind::Video, 0, 5_000, Some(ids[0]), false);
        clip.audio_enabled = false;
        timeline.tracks[1].clips.push(clip);

        let plan = build(&settings, &media, &timeline).unwrap();
        assert!(plan.audio.is_empty());
        assert_eq!(plan.video_clip_count(), 1);

        let _ = std::fs::remove_file(&media.assets[0].path);
    }

    #[test]
    fn missing_source_is_an_error_not_silently_dropped() {
        let (media, mut timeline, settings, ids) = project(1);
        let _ = std::fs::remove_file(&media.assets[0].path);
        timeline.tracks[1].clips.push(Clip::new(
            "视频",
            MediaKind::Video,
            0,
            5_000,
            Some(ids[0]),
            true,
        ));

        let error = build(&settings, &media, &timeline).expect_err("缺失素材应当报错");
        assert!(error.contains("缺失"), "{error}");
    }

    #[test]
    fn placeholder_asset_is_rejected_with_reason() {
        let (mut media, mut timeline, settings, ids) = project(1);
        media.assets[0].path = PathBuf::new();
        timeline.tracks[1].clips.push(Clip::new(
            "占位",
            MediaKind::Video,
            0,
            5_000,
            Some(ids[0]),
            false,
        ));

        let error = build(&settings, &media, &timeline).expect_err("占位素材应当报错");
        assert!(error.contains("示例占位素材"), "{error}");
    }

    #[test]
    fn empty_timeline_is_rejected() {
        let (media, timeline, settings, _) = project(0);
        assert!(build(&settings, &media, &timeline).is_err());
    }

    #[test]
    fn source_time_uses_clip_in_point_and_position() {
        let mut clip = Clip::new("片段", MediaKind::Video, 2_000, 4_000, None, false);
        clip.source_in_ms = 1_500;
        assert_eq!(source_time_at(&clip, 2_000), 1_500);
        assert_eq!(source_time_at(&clip, 3_000), 2_500);
        assert_eq!(source_time_at(&clip, 6_000), 5_500);

        let image = Clip::new("图片", MediaKind::Image, 2_000, 4_000, None, false);
        assert_eq!(source_time_at(&image, 5_000), 0);
    }
}
