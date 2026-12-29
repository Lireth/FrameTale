//! 项目数据模型：设置、素材、轨道与片段。整个 `Project` 是撤销/重做与保存的最小快照单元。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::media::library::{MediaAsset, MediaKind};
use crate::timeline::model::{Clip, Track, TrackKind};

/// 项目文件格式版本。
pub const PROJECT_FORMAT_VERSION: u32 = 1;

/// 项目输出设置。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub sample_rate: u32,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            sample_rate: 48000,
        }
    }
}

/// 分辨率预设（项目设置对话框使用）。
pub struct ResolutionPreset {
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

pub const RESOLUTION_PRESETS: [ResolutionPreset; 4] = [
    ResolutionPreset {
        label: "1920 × 1080 · 16:9",
        width: 1920,
        height: 1080,
    },
    ResolutionPreset {
        label: "1280 × 720 · 16:9",
        width: 1280,
        height: 720,
    },
    ResolutionPreset {
        label: "3840 × 2160 · 16:9",
        width: 3840,
        height: 2160,
    },
    ResolutionPreset {
        label: "1080 × 1920 · 9:16",
        width: 1080,
        height: 1920,
    },
];

/// 可选帧率。
pub const FPS_OPTIONS: [f64; 4] = [24.0, 25.0, 30.0, 60.0];

/// 项目：FrameTale 的核心数据模型。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format_version: u32,
    pub id: Uuid,
    pub name: String,
    pub settings: ProjectSettings,
    /// 已导入的媒体素材（随项目文件保存）。
    pub media: Vec<MediaAsset>,
    /// 轨道列表，顺序即时间线中从上到下的显示顺序。
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// 新建空项目，并创建默认轨道：V2 叠加 / V1 主视频 / A1 音频。
    pub fn new() -> Self {
        Self {
            format_version: PROJECT_FORMAT_VERSION,
            id: Uuid::new_v4(),
            name: "未命名项目".to_string(),
            settings: ProjectSettings::default(),
            media: Vec::new(),
            tracks: vec![
                Track::new("V2 叠加", TrackKind::Video),
                Track::new("V1 主视频", TrackKind::Video),
                Track::new("A1 音频", TrackKind::Audio),
            ],
        }
    }

    /// 主视频轨道：列表中最靠下的视频轨道（默认即 V1）。
    pub fn primary_video_track_id(&self) -> Option<Uuid> {
        self.tracks
            .iter()
            .rev()
            .find(|t| t.kind == TrackKind::Video)
            .map(|t| t.id)
    }

    pub fn is_primary_video(&self, track_id: Uuid) -> bool {
        self.primary_video_track_id() == Some(track_id)
    }

    /// 项目总时长：所有轨道结束时间的最大值。
    pub fn duration_secs(&self) -> f64 {
        self.tracks.iter().map(|t| t.end_secs()).fold(0.0, f64::max)
    }

    pub fn clip_count(&self) -> usize {
        self.tracks.iter().map(|t| t.clips.len()).sum()
    }

    pub fn asset(&self, id: Uuid) -> Option<&MediaAsset> {
        self.media.iter().find(|a| a.id == id)
    }

    pub fn track(&self, id: Uuid) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: Uuid) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    /// 查找片段及其所在轨道。
    pub fn find_clip(&self, clip_id: Uuid) -> Option<(&Track, &Clip)> {
        for track in &self.tracks {
            if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id) {
                return Some((track, clip));
            }
        }
        None
    }

    /// 添加素材到媒体库（同名同路径的重复素材仍允许，但返回新 ID）。
    pub fn add_media(&mut self, asset: MediaAsset) -> Uuid {
        let id = asset.id;
        self.media.push(asset);
        id
    }

    /// 将素材作为片段追加到合适的轨道末尾。
    ///
    /// - 音频素材 -> 第一条未锁定的音频轨道；
    /// - 视频/图片素材 -> 主视频轨道（若被锁定则取第一条未锁定的视频轨道）。
    ///
    /// 返回 `(轨道 ID, 片段 ID)`。
    pub fn add_clip_from_asset(&mut self, asset_id: Uuid) -> Result<(Uuid, Uuid), String> {
        let asset = self
            .media
            .iter()
            .find(|a| a.id == asset_id)
            .cloned()
            .ok_or_else(|| "素材不存在".to_string())?;

        let track_id = self.pick_target_track(asset.kind)?;
        let duration = asset.timeline_duration();
        let clip_id = Uuid::new_v4();

        let track = self
            .track_mut(track_id)
            .ok_or_else(|| "目标轨道不存在".to_string())?;
        let start = track.end_secs();
        track.clips.push(Clip {
            id: clip_id,
            asset_id,
            name: asset.name.clone(),
            kind: asset.kind,
            start_secs: start,
            duration_secs: duration,
            source_in_secs: 0.0,
        });
        Ok((track_id, clip_id))
    }

    fn pick_target_track(&self, kind: MediaKind) -> Result<Uuid, String> {
        match kind {
            MediaKind::Audio => {
                let audio_tracks: Vec<&Track> = self
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Audio)
                    .collect();
                if audio_tracks.is_empty() {
                    return Err("项目中没有音频轨道，请先添加音频轨道".to_string());
                }
                audio_tracks
                    .iter()
                    .find(|t| !t.locked)
                    .map(|t| t.id)
                    .ok_or_else(|| "音频轨道已锁定，无法添加片段".to_string())
            }
            MediaKind::Video | MediaKind::Image => {
                let video_tracks: Vec<&Track> = self
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Video)
                    .collect();
                if video_tracks.is_empty() {
                    return Err("项目中没有视频轨道，请先添加视频轨道".to_string());
                }
                if let Some(primary) = self.primary_video_track_id()
                    && let Some(t) = video_tracks.iter().find(|t| t.id == primary && !t.locked)
                {
                    return Ok(t.id);
                }
                video_tracks
                    .iter()
                    .find(|t| !t.locked)
                    .map(|t| t.id)
                    .ok_or_else(|| "视频轨道已锁定，无法添加片段".to_string())
            }
        }
    }

    /// 从时间线移除片段。
    pub fn remove_clip(&mut self, clip_id: Uuid) -> Option<Clip> {
        for track in &mut self.tracks {
            if let Some(index) = track.clips.iter().position(|c| c.id == clip_id) {
                return Some(track.clips.remove(index));
            }
        }
        None
    }

    /// 添加一条轨道并返回其 ID。
    ///
    /// 视频轨道插入到轨道列表顶部（叠放层级最高），音频轨道追加到底部。
    pub fn add_track(&mut self, kind: TrackKind) -> Uuid {
        let count = self.tracks.iter().filter(|t| t.kind == kind).count();
        let track = match kind {
            TrackKind::Video => Track::new(format!("V{} 叠加", count + 1), TrackKind::Video),
            TrackKind::Audio => Track::new(format!("A{} 音频", count + 1), TrackKind::Audio),
        };
        let id = track.id;
        match kind {
            TrackKind::Video => self.tracks.insert(0, track),
            TrackKind::Audio => self.tracks.push(track),
        }
        id
    }

    /// 校验项目结构的基本一致性（加载外部文件后调用）。
    pub fn validate(&self) -> Result<(), String> {
        if self.settings.width == 0 || self.settings.height == 0 {
            return Err("项目分辨率无效".to_string());
        }
        if !(self.settings.fps.is_finite() && self.settings.fps > 0.0) {
            return Err("项目帧率无效".to_string());
        }
        for track in &self.tracks {
            for clip in &track.clips {
                if !(clip.start_secs.is_finite()
                    && clip.start_secs >= 0.0
                    && clip.duration_secs.is_finite()
                    && clip.duration_secs > 0.0)
                {
                    return Err(format!("轨道「{}」包含无效片段", track.name));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::library::MediaAsset;
    use std::path::PathBuf;

    fn test_asset(name: &str, kind: MediaKind, duration: Option<f64>) -> MediaAsset {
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
            audio_codec: None,
            channels: None,
            channel_layout: None,
            sample_rate: None,
            bit_rate: None,
            container: Some("mp4".into()),
            imported_at: 0,
            probe_error: None,
        }
    }

    #[test]
    fn default_tracks() {
        let project = Project::new();
        let names: Vec<&str> = project.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["V2 叠加", "V1 主视频", "A1 音频"]);
        assert_eq!(project.duration_secs(), 0.0);
        assert_eq!(project.clip_count(), 0);
        // 主视频轨道是列表中最靠下的视频轨道（V1）
        let primary = project.primary_video_track_id().unwrap();
        assert_eq!(project.track(primary).unwrap().name, "V1 主视频");
    }

    #[test]
    fn adding_clips_appends_and_routes_by_kind() {
        let mut project = Project::new();
        let video = test_asset("a.mp4", MediaKind::Video, Some(10.0));
        let video_id = project.add_media(video);
        let (track_id, clip_id) = project.add_clip_from_asset(video_id).unwrap();
        assert_eq!(project.track(track_id).unwrap().name, "V1 主视频");
        assert_eq!(project.clip_count(), 1);
        assert_eq!(project.duration_secs(), 10.0);
        assert!(project.find_clip(clip_id).is_some());

        // 第二个片段追加到末尾
        let (_, clip2) = project.add_clip_from_asset(video_id).unwrap();
        let (_, c2) = project.find_clip(clip2).unwrap();
        assert_eq!(c2.start_secs, 10.0);
        assert_eq!(project.duration_secs(), 20.0);

        // 音频素材路由到音频轨道
        let audio = test_asset("b.mp3", MediaKind::Audio, Some(30.0));
        let audio_id = project.add_media(audio);
        let (audio_track, _) = project.add_clip_from_asset(audio_id).unwrap();
        assert_eq!(project.track(audio_track).unwrap().name, "A1 音频");
        assert_eq!(project.duration_secs(), 30.0);
    }

    #[test]
    fn locked_track_is_rejected() {
        let mut project = Project::new();
        let audio = test_asset("b.mp3", MediaKind::Audio, Some(30.0));
        let audio_id = project.add_media(audio);
        for track in &mut project.tracks {
            track.locked = true;
        }
        let err = project.add_clip_from_asset(audio_id).unwrap_err();
        assert!(err.contains("锁定"));
    }

    #[test]
    fn remove_clip_and_add_tracks() {
        let mut project = Project::new();
        let asset = test_asset("a.mp4", MediaKind::Video, Some(4.0));
        let asset_id = project.add_media(asset);
        let (_, clip_id) = project.add_clip_from_asset(asset_id).unwrap();
        assert!(project.remove_clip(clip_id).is_some());
        assert!(project.remove_clip(clip_id).is_none());
        assert_eq!(project.clip_count(), 0);

        let new_video = project.add_track(TrackKind::Video);
        assert_eq!(project.track(new_video).unwrap().name, "V3 叠加");
        assert_eq!(project.tracks[0].id, new_video);
        let new_audio = project.add_track(TrackKind::Audio);
        assert_eq!(project.track(new_audio).unwrap().name, "A2 音频");
        assert_eq!(project.tracks.last().unwrap().id, new_audio);
    }

    #[test]
    fn validate_rejects_bad_settings() {
        let mut project = Project::new();
        project.settings.width = 0;
        assert!(project.validate().is_err());
    }
}
