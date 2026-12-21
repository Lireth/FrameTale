//! 时间线数据模型。
//!
//! 时间线以「整数毫秒」为唯一时间基准，缩放与滚动只影响渲染换算，不改变数据。
//! 片段同时记录时间线位置（`start_ms`）、持续时间（`duration_ms`）与源素材入点
//! （`source_in_ms`），因此裁剪、分割都能精确还原到源素材上的区间。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::media::model::MediaKind;

/// 片段最短持续时间（毫秒），避免裁剪 / 分割产生不可见片段。
pub const MIN_CLIP_MS: i64 = 100;

/// 片段默认音量（原始音量）。
pub const DEFAULT_CLIP_VOLUME: f32 = 1.0;
/// 音量下限（静音）。
pub const MIN_CLIP_VOLUME: f32 = 0.0;
/// 音量上限（+6 dB）。
pub const MAX_CLIP_VOLUME: f32 = 2.0;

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

    /// 中文标签。
    pub fn label(self) -> &'static str {
        match self {
            TrackKind::Overlay => "叠加轨道",
            TrackKind::Video => "视频轨道",
            TrackKind::Audio => "音频轨道",
        }
    }
}

/// 时间线上的一个片段。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: Uuid,
    pub name: String,
    pub kind: MediaKind,
    /// 在时间线上的起始位置（毫秒）。
    pub start_ms: i64,
    /// 在时间线上占用的持续时间（毫秒）。
    pub duration_ms: i64,
    /// 源素材入点（毫秒），裁剪片段左边界时增加。
    ///
    /// 源出点 = `source_in_ms + duration_ms`（不含变速）。
    #[serde(default)]
    pub source_in_ms: i64,
    /// 引用的素材 id，便于后续剪辑引擎回查。
    pub asset_id: Option<Uuid>,
    /// 素材文件缺失时的标记（渲染为虚线边框）。
    pub missing: bool,
    /// 是否使用片段自带音频。
    ///
    /// 视频片段的音频默认参与合成；执行「音视频分离」后置为 `false`，
    /// 音频改由音频轨道上的独立片段承载。
    #[serde(default = "default_clip_audio_enabled")]
    pub audio_enabled: bool,
    /// 片段音量倍率（0 为静音，1 为原始音量，上限 +6 dB）。
    #[serde(default = "default_clip_volume")]
    pub volume: f32,
}

/// 旧项目没有该字段时，视频片段默认带音频。
fn default_clip_audio_enabled() -> bool {
    true
}

/// 旧项目没有该字段时使用原始音量。
fn default_clip_volume() -> f32 {
    DEFAULT_CLIP_VOLUME
}

impl Clip {
    /// 片段结束时间。
    pub fn end_ms(&self) -> i64 {
        self.start_ms + self.duration_ms
    }

    /// 源素材出点。
    pub fn source_out_ms(&self) -> i64 {
        self.source_in_ms + self.duration_ms
    }

    /// 原始构造：源入点为 0。
    pub fn new(
        name: impl Into<String>,
        kind: MediaKind,
        start_ms: i64,
        duration_ms: i64,
        asset_id: Option<Uuid>,
        missing: bool,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            kind,
            start_ms,
            duration_ms,
            source_in_ms: 0,
            asset_id,
            missing,
            audio_enabled: true,
            volume: DEFAULT_CLIP_VOLUME,
        }
    }

    /// 音量的百分比展示值。
    pub fn volume_percent(&self) -> i32 {
        (self.volume.clamp(MIN_CLIP_VOLUME, MAX_CLIP_VOLUME) * 100.0).round() as i32
    }

    /// 当前片段是否与某个时间点相交。
    pub fn contains_ms(&self, ms: i64) -> bool {
        self.start_ms <= ms && self.end_ms() > ms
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

    /// 轨道是否属于画面类（叠加层或主视频）。
    pub fn is_video_like(&self) -> bool {
        matches!(self.kind, TrackKind::Overlay | TrackKind::Video)
    }

    /// 轨道是否接受某类素材。
    pub fn accepts(&self, kind: MediaKind) -> bool {
        match kind {
            MediaKind::Audio => self.kind == TrackKind::Audio,
            _ => self.is_video_like(),
        }
    }

    /// 插入片段并保持按起始时间排序。
    pub fn insert_clip(&mut self, clip: Clip) {
        self.clips.push(clip);
        self.clips.sort_by_key(|clip| clip.start_ms);
    }

    /// 按 id 查找片段。
    pub fn clip(&self, clip_id: Uuid) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == clip_id)
    }

    /// 按 id 查找片段（可变）。
    pub fn clip_mut(&mut self, clip_id: Uuid) -> Option<&mut Clip> {
        self.clips.iter_mut().find(|clip| clip.id == clip_id)
    }

    /// 按 id 移除片段。
    pub fn remove_clip(&mut self, clip_id: Uuid) -> Option<Clip> {
        let index = self.clips.iter().position(|clip| clip.id == clip_id)?;
        Some(self.clips.remove(index))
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

/// 复制到剪贴板的片段（保留来源轨道，粘贴时优先回到同一轨道）。
#[derive(Clone, Debug)]
pub struct ClipboardClip {
    pub track_id: Uuid,
    pub clip: Clip,
}

/// 时间线整体状态。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Timeline {
    pub tracks: Vec<Track>,
    pub playhead_ms: i64,
    /// 缩放：每秒像素数。
    pub pixels_per_second: f32,
    /// 横向滚动偏移（毫秒），运行期视图状态，不写入项目文件。
    #[serde(skip)]
    pub scroll_ms: i64,
    /// 轨道区纵向滚动偏移（像素），运行期视图状态，不写入项目文件。
    #[serde(skip)]
    pub scroll_y_px: f32,
    /// 是否吸附到 10ms 网格（运行期开关，不写入项目文件）。
    #[serde(skip, default = "default_snap_enabled")]
    pub snap_enabled: bool,
}

/// 吸附默认开启。
fn default_snap_enabled() -> bool {
    true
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
            scroll_ms: 0,
            scroll_y_px: 0.0,
            snap_enabled: true,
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

    /// 刻度总时长：内容时长 + 10 秒缓冲，至少 30 秒，并向上取整到整 10 秒。
    pub fn ruler_duration_ms(&self) -> i64 {
        let content = (self.content_duration_ms() + 10_000).max(MIN_VISIBLE_MS);
        let step = 10_000;
        (content + step - 1) / step * step
    }

    /// 毫秒 -> 像素（相对时间线左端，不含滚动偏移）。
    pub fn ms_to_px(&self, ms: i64) -> f32 {
        ms as f32 / 1000.0 * self.pixels_per_second
    }

    /// 像素 -> 毫秒。
    pub fn px_to_ms(&self, px: f32) -> i64 {
        (px / self.pixels_per_second * 1000.0).round() as i64
    }

    /// 当前横向滚动偏移（像素）。
    pub fn scroll_px(&self) -> f32 {
        self.ms_to_px(self.scroll_ms)
    }

    /// 设置滚动偏移（像素），`visible_px` 为可视宽度。
    pub fn set_scroll_px(&mut self, px: f32, visible_px: f32) {
        let max_px = (self.ms_to_px(self.ruler_duration_ms()) - visible_px).max(0.0);
        let clamped = px.clamp(0.0, max_px);
        self.scroll_ms = self.px_to_ms(clamped);
        if self.scroll_ms < 0 {
            self.scroll_ms = 0;
        }
    }

    /// 把毫秒换算为视口内像素位置（扣除滚动）。
    pub fn ms_to_view_px(&self, ms: i64) -> f32 {
        self.ms_to_px(ms) - self.scroll_px()
    }

    /// 视口内像素位置换算为毫秒（加上滚动）。
    pub fn view_px_to_ms(&self, px: f32) -> i64 {
        self.px_to_ms(px + self.scroll_px())
    }

    /// 所有轨道的总高度（像素）。
    pub fn lanes_height(&self) -> f32 {
        self.tracks
            .iter()
            .map(|track| track.kind.height())
            .sum::<f32>()
    }

    /// 设置纵向滚动偏移，`visible_px` 为轨道区可视高度。
    pub fn set_scroll_y(&mut self, px: f32, visible_px: f32) {
        let max = (self.lanes_height() - visible_px).max(0.0);
        self.scroll_y_px = px.clamp(0.0, max);
    }

    /// 纵向滚动后重新夹取，保证缩放或删轨后不会滚出内容。
    pub fn clamp_scroll_y(&mut self, visible_px: f32) {
        self.set_scroll_y(self.scroll_y_px, visible_px);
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

    /// 定位播放头，并在必要时横向滚动以保证播放头可见。
    pub fn set_playhead_ms_visible(&mut self, ms: i64, visible_px: f32) {
        self.set_playhead_ms(ms);
        let x = self.ms_to_px(self.playhead_ms) - self.scroll_px();
        if x < 0.0 {
            self.set_scroll_px(self.ms_to_px(self.playhead_ms) - 16.0, visible_px);
        } else if x > visible_px - 16.0 {
            self.set_scroll_px(
                self.ms_to_px(self.playhead_ms) - visible_px + 48.0,
                visible_px,
            );
        }
    }

    /// 按轨道 id 查找轨道。
    pub fn track(&self, id: Uuid) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// 按轨道 id 查找轨道（可变）。
    pub fn track_mut(&mut self, id: Uuid) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|track| track.id == id)
    }

    /// 轨道在数组中的顺序（即界面从上到下的顺序）。
    pub fn track_index(&self, id: Uuid) -> Option<usize> {
        self.tracks.iter().position(|track| track.id == id)
    }

    /// 按轨道与片段 id 查找片段。
    pub fn clip(&self, track_id: Uuid, clip_id: Uuid) -> Option<&Clip> {
        self.track(track_id)?.clip(clip_id)
    }

    /// 按轨道与片段 id 查找片段（可变）。
    pub fn clip_mut(&mut self, track_id: Uuid, clip_id: Uuid) -> Option<&mut Clip> {
        self.track_mut(track_id)?.clip_mut(clip_id)
    }

    /// 移除片段。
    pub fn remove_clip(&mut self, track_id: Uuid, clip_id: Uuid) -> Option<Clip> {
        self.track_mut(track_id)?.remove_clip(clip_id)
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

    #[test]
    fn scroll_is_clamped_to_content() {
        let mut timeline = Timeline::new_default();
        timeline.set_scroll_px(500.0, 400.0);
        assert!(timeline.scroll_ms >= 0);
        // 内容很短时不允许滚过内容宽度
        let max = timeline.ms_to_px(timeline.ruler_duration_ms()) - 400.0;
        assert!(timeline.scroll_px() <= max.max(0.0) + 1.0);

        timeline.set_scroll_px(-50.0, 400.0);
        assert_eq!(timeline.scroll_ms, 0);
    }

    #[test]
    fn clip_source_and_timeline_ranges_are_independent() {
        let mut clip = Clip::new("片段", MediaKind::Video, 2_000, 3_000, None, false);
        clip.source_in_ms = 1_500;
        assert_eq!(clip.end_ms(), 5_000);
        assert_eq!(clip.source_out_ms(), 4_500);
        assert!(clip.contains_ms(2_000));
        assert!(!clip.contains_ms(5_000));
    }

    #[test]
    fn track_accepts_matching_media_kind() {
        let video = Track::new(TrackKind::Video, "V1");
        let audio = Track::new(TrackKind::Audio, "A1");
        assert!(video.accepts(MediaKind::Video));
        assert!(video.accepts(MediaKind::Image));
        assert!(!video.accepts(MediaKind::Audio));
        assert!(audio.accepts(MediaKind::Audio));
        assert!(!audio.accepts(MediaKind::Video));
    }
}
