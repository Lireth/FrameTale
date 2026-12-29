//! 轨道与片段数据模型（可序列化到项目文件）。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::media::library::MediaKind;

/// 轨道类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
}

impl TrackKind {
    pub fn label(self) -> &'static str {
        match self {
            TrackKind::Video => "视频",
            TrackKind::Audio => "音频",
        }
    }
}

/// 时间线片段：引用一个媒体素材在时间线上的一个区间。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: Uuid,
    /// 引用的素材 ID（对应 `Project::media`）。
    pub asset_id: Uuid,
    /// 片段显示名（素材文件名）。
    pub name: String,
    /// 素材类型，决定片段配色与图标。
    pub kind: MediaKind,
    /// 在时间线上的起始时间（秒）。
    pub start_secs: f64,
    /// 在时间线上的持续时长（秒）。
    pub duration_secs: f64,
    /// 源素材入点（秒）。本轮恒为 0，为后续裁剪预留。
    pub source_in_secs: f64,
}

impl Clip {
    pub fn end_secs(&self) -> f64 {
        self.start_secs + self.duration_secs
    }
}

/// 轨道：包含一组按起始时间排列的片段。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Uuid,
    /// 展示名，例如 `V1 主视频`、`A1 音频`。
    pub name: String,
    pub kind: TrackKind,
    pub locked: bool,
    pub muted: bool,
    pub hidden: bool,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(name: impl Into<String>, kind: TrackKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            kind,
            locked: false,
            muted: false,
            hidden: false,
            clips: Vec::new(),
        }
    }

    /// 轨道内容结束时间（秒）。
    pub fn end_secs(&self) -> f64 {
        self.clips.iter().map(|c| c.end_secs()).fold(0.0, f64::max)
    }

    /// 轨道内全部片段的边界吸附点。
    pub fn snap_points(&self) -> Vec<f64> {
        let mut points = Vec::with_capacity(self.clips.len() * 2);
        for clip in &self.clips {
            points.push(clip.start_secs);
            points.push(clip.end_secs());
        }
        points
    }

    /// 轨道在时间线中的高度（像素）：主视频轨道 72，其余视频 56，音频 56。
    pub fn lane_height(&self, is_primary_video: bool) -> f32 {
        use crate::ui::theme::layout;
        match self.kind {
            TrackKind::Audio => layout::LANE_A_H,
            TrackKind::Video if is_primary_video => layout::LANE_V1_H,
            TrackKind::Video => layout::LANE_V_H,
        }
    }
}
