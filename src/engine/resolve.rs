//! 预览与播放的纯逻辑解析：按轨道顺序与时间解析可见画面片段、音频片段与预览解码尺寸。

use std::path::PathBuf;

use uuid::Uuid;

use crate::media::library::{MediaAsset, MediaKind};
use crate::project::model::Project;
use crate::timeline::model::{Clip, Track, TrackKind};

/// 预览解码尺寸上限（与界面预览画框最大 816px 宽匹配，避免按 1080p 全尺寸解码）。
pub const PREVIEW_MAX_WIDTH: u32 = 800;
pub const PREVIEW_MAX_HEIGHT: u32 = 450;

/// 给定时间点应显示的可见画面片段。
#[derive(Clone, Debug, PartialEq)]
pub struct VisualSelection {
    pub clip_id: Uuid,
    pub asset_id: Uuid,
    pub asset_path: PathBuf,
    pub kind: MediaKind,
    /// 源素材时间（秒）；图片恒为 0。
    pub source_time_secs: f64,
    /// 源素材帧率；图片或缺失时回退项目帧率。
    pub source_fps: f64,
}

/// 给定时间点应播放的音频来源（MVP 单音频源）。
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSelection {
    pub clip_id: Uuid,
    pub asset_id: Uuid,
    pub asset_path: PathBuf,
    pub source_time_secs: f64,
}

/// 规范化帧率：无效值回退 30fps。
pub fn valid_fps(fps: f64) -> f64 {
    if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        30.0
    }
}

/// 将源时间映射为源帧序号（向下取整，带微小容差避免浮点误差错位）。
pub fn frame_index_at(time_secs: f64, fps: f64) -> u64 {
    if !time_secs.is_finite() || time_secs <= 0.0 {
        return 0;
    }
    let fps = valid_fps(fps);
    (time_secs * fps + 1e-4).floor().max(0.0) as u64
}

/// 计算预览解码尺寸：按项目宽高比缩放到 `800×450` 以内，并取最近的偶数。
pub fn preview_dimensions(project_width: u32, project_height: u32) -> (u32, u32) {
    let w = project_width.max(1) as f64;
    let h = project_height.max(1) as f64;
    let scale = (PREVIEW_MAX_WIDTH as f64 / w)
        .min(PREVIEW_MAX_HEIGHT as f64 / h)
        .min(1.0);
    let to_even = |value: f64| -> u32 {
        let half = (value * scale / 2.0).round() as u32;
        half.max(1) * 2
    };
    (to_even(w), to_even(h))
}

/// 素材是否包含可播放音频。
pub fn asset_has_audio(asset: &MediaAsset) -> bool {
    asset.kind == MediaKind::Audio || asset.audio_codec.is_some()
}

fn clip_at(track: &Track, time_secs: f64) -> Option<&Clip> {
    track
        .clips
        .iter()
        .find(|clip| time_secs >= clip.start_secs && time_secs < clip.end_secs())
}

/// 解析给定时间点最上层可见的视频/图片片段。
///
/// - 轨道列表顺序即从上到下，先命中的轨道层级更高；
/// - 跳过隐藏轨道与非视频轨道；
/// - 多视频轨只取最上层可见片段，不做 alpha 叠加；
/// - 片段区间为 `[start, end)`。
pub fn resolve_visual(project: &Project, time_secs: f64) -> Option<VisualSelection> {
    if !time_secs.is_finite() || time_secs < 0.0 {
        return None;
    }
    let project_fps = valid_fps(project.settings.fps);
    for track in &project.tracks {
        if track.kind != TrackKind::Video || track.hidden {
            continue;
        }
        let Some(clip) = clip_at(track, time_secs) else {
            continue;
        };
        let Some(asset) = project.asset(clip.asset_id) else {
            continue;
        };
        let kind = if asset.kind == MediaKind::Image {
            MediaKind::Image
        } else {
            clip.kind
        };
        let source_time_secs = if kind == MediaKind::Image {
            0.0
        } else {
            (clip.source_in_secs + (time_secs - clip.start_secs)).max(0.0)
        };
        let source_fps = if kind == MediaKind::Image {
            project_fps
        } else {
            asset
                .frame_rate
                .filter(|fps| fps.is_finite() && *fps > 0.0)
                .unwrap_or(project_fps)
        };
        return Some(VisualSelection {
            clip_id: clip.id,
            asset_id: asset.id,
            asset_path: asset.path.clone(),
            kind,
            source_time_secs,
            source_fps,
        });
    }
    None
}

/// 逐帧步进使用的帧率：当前可见视频片段优先使用素材帧率（保证跨帧率时画面实际变化一帧），
/// 图片、空隙或非视频时回退项目帧率。
pub fn step_frame_fps(project: &Project, time_secs: f64) -> f64 {
    match resolve_visual(project, time_secs) {
        Some(selection) if selection.kind == MediaKind::Video => selection.source_fps,
        _ => valid_fps(project.settings.fps),
    }
}

/// 解析给定时间点应播放的音频片段。
///
/// 优先级：未静音、未隐藏的音频轨道片段优先，其次为带音轨的视频片段；
/// 同类轨道按从上到下顺序取第一个命中片段。轨道 `muted` 或 `hidden` 时不参与。
pub fn resolve_audio(project: &Project, time_secs: f64) -> Option<AudioSelection> {
    if !time_secs.is_finite() || time_secs < 0.0 {
        return None;
    }
    for audio_track_pass in [true, false] {
        for track in &project.tracks {
            if track.hidden || track.muted {
                continue;
            }
            let is_audio_track = track.kind == TrackKind::Audio;
            if is_audio_track != audio_track_pass {
                continue;
            }
            let Some(clip) = clip_at(track, time_secs) else {
                continue;
            };
            let Some(asset) = project.asset(clip.asset_id) else {
                continue;
            };
            if !asset_has_audio(asset) {
                continue;
            }
            let source_time_secs = (clip.source_in_secs + (time_secs - clip.start_secs)).max(0.0);
            return Some(AudioSelection {
                clip_id: clip.id,
                asset_id: asset.id,
                asset_path: asset.path.clone(),
                source_time_secs,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::model::Track;
    use uuid::Uuid;

    fn test_asset(
        name: &str,
        kind: MediaKind,
        duration: Option<f64>,
        has_audio: bool,
    ) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(name),
            kind,
            file_size: 1024,
            duration_secs: duration,
            width: Some(1920),
            height: Some(1080),
            frame_rate: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: has_audio.then(|| "aac".into()),
            channels: has_audio.then_some(2),
            channel_layout: has_audio.then(|| "stereo".into()),
            sample_rate: has_audio.then_some(48000),
            bit_rate: None,
            container: Some("mp4".into()),
            imported_at: 0,
            probe_error: None,
        }
    }

    fn push_clip(track: &mut Track, asset: &MediaAsset, start: f64, duration: f64) {
        use crate::timeline::model::Clip;
        track.clips.push(Clip {
            id: Uuid::new_v4(),
            asset_id: asset.id,
            name: asset.name.clone(),
            kind: asset.kind,
            start_secs: start,
            duration_secs: duration,
            source_in_secs: 0.0,
        });
    }

    fn project_with_tracks() -> (Project, MediaAsset, MediaAsset, MediaAsset) {
        let mut project = Project::new();
        let video = test_asset("v.mp4", MediaKind::Video, Some(10.0), true);
        let image = test_asset("i.png", MediaKind::Image, None, false);
        let audio = test_asset("a.mp3", MediaKind::Audio, Some(20.0), true);
        project.add_media(video.clone());
        project.add_media(image.clone());
        project.add_media(audio.clone());
        (project, video, image, audio)
    }

    #[test]
    fn preview_dimensions_fit_within_cap() {
        assert_eq!(preview_dimensions(1920, 1080), (800, 450));
        assert_eq!(preview_dimensions(3840, 2160), (800, 450));
        assert_eq!(preview_dimensions(1280, 720), (800, 450));
        assert_eq!(preview_dimensions(1080, 1920), (254, 450));
        assert_eq!(preview_dimensions(640, 360), (640, 360));
        let (w, h) = preview_dimensions(1001, 777);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        assert!(w <= PREVIEW_MAX_WIDTH && h <= PREVIEW_MAX_HEIGHT);
    }

    #[test]
    fn frame_index_rounds_down_with_epsilon() {
        assert_eq!(frame_index_at(0.0, 30.0), 0);
        assert_eq!(frame_index_at(1.0 / 30.0, 30.0), 1);
        assert_eq!(frame_index_at(2.0 / 30.0 - 1e-9, 30.0), 2);
        assert_eq!(frame_index_at(1.0, 24.0), 24);
        assert_eq!(frame_index_at(-1.0, 30.0), 0);
        assert_eq!(frame_index_at(f64::NAN, 30.0), 0);
    }

    #[test]
    fn resolve_visual_picks_topmost_visible_clip() {
        let (mut project, video, image, _) = project_with_tracks();
        let v2 = 0; // 默认第一轨 V2 叠加
        let v1 = 1; // V1 主视频
        push_clip(&mut project.tracks[v1], &video, 0.0, 10.0);
        push_clip(&mut project.tracks[v2], &image, 2.0, 5.0);

        let sel = resolve_visual(&project, 3.0).unwrap();
        assert_eq!(sel.asset_id, image.id);
        assert_eq!(sel.kind, MediaKind::Image);
        assert_eq!(sel.source_time_secs, 0.0);

        let sel = resolve_visual(&project, 1.0).unwrap();
        assert_eq!(sel.asset_id, video.id);
        assert!((sel.source_time_secs - 1.0).abs() < 1e-9);

        // 隐藏上层轨道后回落到 V1
        project.tracks[v2].hidden = true;
        let sel = resolve_visual(&project, 3.0).unwrap();
        assert_eq!(sel.asset_id, video.id);
        assert!((sel.source_time_secs - 3.0).abs() < 1e-9);

        // 片段区间为 [start, end)
        assert!(resolve_visual(&project, 10.0).is_none());
        assert!(resolve_visual(&project, -0.1).is_none());
    }

    #[test]
    fn resolve_visual_skips_gaps_and_missing_assets() {
        let (mut project, video, _, _) = project_with_tracks();
        push_clip(&mut project.tracks[1], &video, 5.0, 2.0);
        assert!(resolve_visual(&project, 0.0).is_none());
        assert!(resolve_visual(&project, 4.9).is_none());
        assert!(resolve_visual(&project, 5.0).is_some());
        assert!(resolve_visual(&project, 7.0).is_none());
        project.media.clear();
        assert!(resolve_visual(&project, 5.0).is_none());
    }

    #[test]
    fn step_frame_fps_prefers_visible_video_source_fps() {
        let (mut project, _, image, _) = project_with_tracks();
        let mut video24 = test_asset("v24.mp4", MediaKind::Video, Some(10.0), false);
        video24.frame_rate = Some(24.0);
        project.add_media(video24.clone());
        push_clip(&mut project.tracks[1], &video24, 0.0, 5.0);
        assert_eq!(step_frame_fps(&project, 1.0), 24.0);

        // 按源帧率步进 1/24s，源帧号恰好 +1；按 30fps 项目帧率步进则可能不换帧
        let t = 1.0;
        let f0 = frame_index_at(t, 24.0);
        assert_eq!(frame_index_at(t + 1.0 / 24.0, 24.0), f0 + 1);
        assert_eq!(frame_index_at(t + 1.0 / 30.0, 24.0), f0);

        // 图片覆盖在上层时回退项目帧率
        push_clip(&mut project.tracks[0], &image, 0.5, 2.0);
        assert_eq!(step_frame_fps(&project, 1.0), 30.0);

        // 空隙回退项目帧率
        assert_eq!(step_frame_fps(&project, 8.0), 30.0);
    }

    #[test]
    fn resolve_audio_prefers_audio_track_and_honors_mute() {
        let (mut project, video, _, audio) = project_with_tracks();
        push_clip(&mut project.tracks[1], &video, 0.0, 10.0);
        let a1 = 2; // A1 音频
        push_clip(&mut project.tracks[a1], &audio, 0.0, 10.0);

        let sel = resolve_audio(&project, 2.0).unwrap();
        assert_eq!(sel.asset_id, audio.id);
        assert!((sel.source_time_secs - 2.0).abs() < 1e-9);

        // 静音音频轨道后回落到视频片段自带音轨
        project.tracks[a1].muted = true;
        let sel = resolve_audio(&project, 2.0).unwrap();
        assert_eq!(sel.asset_id, video.id);

        // 隐藏视频轨道后无音频源
        project.tracks[1].hidden = true;
        assert!(resolve_audio(&project, 2.0).is_none());
    }

    #[test]
    fn resolve_audio_skips_silent_media() {
        let (mut project, _, image, _) = project_with_tracks();
        push_clip(&mut project.tracks[1], &image, 0.0, 5.0);
        assert!(resolve_audio(&project, 1.0).is_none());
    }
}
