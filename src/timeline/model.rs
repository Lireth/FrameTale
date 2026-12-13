//! 时间线数据模型。
//!
//! 时间线以毫秒为时间单位，缩放只影响渲染换算，不改变数据。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::media::model::MediaKind;

/// 轨道类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    /// 叠加层（画中画、字幕、水印）。
    Overlay,
    /// 主视频轨道。
    Video,
    /// 音频轨道。
    Audio,
}

impl TrackKind {
    /// 轨道高度。
    pub fn height(self) -> f32 {
        match self {
            TrackKind::Video => crate::core::theme::metrics::LANE_PRIMARY_H,
            _ => crate::core::theme::metrics::LANE_SECONDARY_H,
        }
    }
}

/// 时间线上的一个片段。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: Uuid,
    pub name: String,
    pub kind: MediaKind,
    pub start_ms: i64,
    pub duration_ms: i64,
    /// 引用的素材 id，便于后续剪辑引擎回查。
    pub asset_id: Option<Uuid>,
    /// 素材文件缺失时的标记（渲染为虚线边框）。
    pub missing: bool,
}

impl Clip {
    /// 片段结束时间。
    pub fn end_ms(&self) -> i64 {
        self.start_ms + self.duration_ms
    }
}

/// 一条轨道。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: Uuid,
    pub kind: TrackKind,
    pub name: String,
    pub clips: Vec<Clip>,
    pub muted: bool,
    pub locked: bool,
    pub hidden: bool,
}

impl Track {
    /// 新建轨道。
    pub fn new(kind: TrackKind, name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            name: name.into(),
            clips: Vec::new(),
            muted: false,
            locked: false,
            hidden: false,
        }
    }

    /// 轨道中最晚的结束时间。
    pub fn content_end_ms(&self) -> i64 {
        self.clips
            .iter()
            .map(|clip| clip.end_ms())
            .max()
            .unwrap_or(0)
    }
}

/// 时间线整体状态。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    pub playhead_ms: i64,
    /// 缩放：每秒像素数。
    pub pixels_per_second: f32,
}

/// 缩放下限（每秒 8 像素）。
pub const MIN_PPS: f32 = 8.0;
/// 缩放上限（每秒 96 像素）。
pub const MAX_PPS: f32 = 96.0;
/// 默认缩放，对应设计稿 100%。
pub const DEFAULT_PPS: f32 = crate::core::theme::metrics::DEFAULT_PPS;
/// 时间线最短可视时长（30 秒），保证空项目也有合理刻度。
pub const MIN_VISIBLE_MS: i64 = 30_000;

impl Default for Timeline {
    fn default() -> Self {
        Self::new_default()
    }
}

impl Timeline {
    /// 默认轨道结构：V2 叠加 / V1 主视频 / A1 音频。
    pub fn new_default() -> Self {
        Self {
            tracks: vec![
                Track::new(TrackKind::Overlay, "V2 叠加"),
                Track::new(TrackKind::Video, "V1 主视频"),
                Track::new(TrackKind::Audio, "A1 音频"),
            ],
            playhead_ms: 0,
            pixels_per_second: DEFAULT_PPS,
        }
    }

    /// 所有轨道中最后一个片段结束的时间。
    pub fn content_duration_ms(&self) -> i64 {
        self.tracks
            .iter()
            .map(|track| track.content_end_ms())
            .max()
            .unwrap_or(0)
    }

    /// 刻度总时长：至少 30 秒，并向上取整到整 10 秒。
    pub fn ruler_duration_ms(&self) -> i64 {
        let content = self.content_duration_ms().max(MIN_VISIBLE_MS);
        let step = 10_000;
        (content + step - 1) / step * step
    }

    /// 毫秒 -> 像素（相对时间线左端）。
    pub fn ms_to_px(&self, ms: i64) -> f32 {
        ms as f32 / 1000.0 * self.pixels_per_second
    }

    /// 像素 -> 毫秒。
    pub fn px_to_ms(&self, px: f32) -> i64 {
        (px / self.pixels_per_second * 1000.0).round() as i64
    }

    /// 以默认缩放为 100% 的缩放百分比。
    pub fn zoom_percent(&self) -> f32 {
        self.pixels_per_second / DEFAULT_PPS * 100.0
    }

    /// 放大（每秒像素数增加）。
    pub fn zoom_in(&mut self) {
        self.pixels_per_second = (self.pixels_per_second * 1.25).clamp(MIN_PPS, MAX_PPS);
    }

    /// 缩小。
    pub fn zoom_out(&mut self) {
        self.pixels_per_second = (self.pixels_per_second / 1.25).clamp(MIN_PPS, MAX_PPS);
    }

    /// 恢复默认缩放。
    pub fn zoom_reset(&mut self) {
        self.pixels_per_second = DEFAULT_PPS;
    }

    /// 是否还能放大。
    pub fn can_zoom_in(&self) -> bool {
        self.pixels_per_second < MAX_PPS - 0.01
    }

    /// 是否还能缩小。
    pub fn can_zoom_out(&self) -> bool {
        self.pixels_per_second > MIN_PPS + 0.01
    }

    /// 定位播放头（自动夹取到合法范围）。
    pub fn set_playhead_ms(&mut self, ms: i64) {
        self.playhead_ms = ms.clamp(0, self.ruler_duration_ms());
    }

    /// 按轨道 id 查找轨道。
    pub fn track(&self, id: Uuid) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// 按 id 找到片段所在的轨道与片段。
    pub fn find_clip(&self, clip_id: Uuid) -> Option<(&Track, &Clip)> {
        self.tracks.iter().find_map(|track| {
            track
                .clips
                .iter()
                .find(|clip| clip.id == clip_id)
                .map(|clip| (track, clip))
        })
    }

    /// 轨道总数。
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tracks_match_design() {
        let timeline = Timeline::new_default();
        assert_eq!(timeline.tracks.len(), 3);
        assert_eq!(timeline.tracks[0].name, "V2 叠加");
        assert_eq!(timeline.tracks[1].name, "V1 主视频");
        assert_eq!(timeline.tracks[2].name, "A1 音频");
    }

    #[test]
    fn zoom_is_clamped_and_relative() {
        let mut timeline = Timeline::new_default();
        assert_eq!(timeline.zoom_percent(), 100.0);
        for _ in 0..40 {
            timeline.zoom_in();
        }
        assert!(timeline.pixels_per_second <= MAX_PPS);
        assert!(!timeline.can_zoom_in());
        timeline.zoom_reset();
        assert_eq!(timeline.pixels_per_second, DEFAULT_PPS);
    }

    #[test]
    fn playhead_is_clamped() {
        let mut timeline = Timeline::new_default();
        timeline.set_playhead_ms(-500);
        assert_eq!(timeline.playhead_ms, 0);
        timeline.set_playhead_ms(999_999);
        assert_eq!(timeline.playhead_ms, timeline.ruler_duration_ms());
    }
}
