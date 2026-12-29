//! 时间线模块：轨道、片段模型与时间线视图状态。

pub mod model;

use uuid::Uuid;

/// 时间线工具。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineTool {
    Select,
    Split,
}

/// 时间线视图状态（会话级，不写入项目文件）。
#[derive(Clone, Debug)]
pub struct TimelineView {
    /// 播放头位置（秒）。
    pub playhead_secs: f64,
    /// 时间线缩放：每秒对应像素数。
    pub px_per_sec: f64,
    /// 横向滚动偏移（像素）。
    pub scroll_x: f64,
    /// 当前选中的轨道。
    pub selected_track: Option<Uuid>,
    /// 当前选中的片段。
    pub selected_clip: Option<Uuid>,
    /// 当前工具。
    pub tool: TimelineTool,
    /// 吸附开关（拖动播放头时吸附到片段边界）。
    pub snapping: bool,
    /// 是否正在拖动播放头。
    pub scrubbing: bool,
    /// 是否正在拖动横向滚动条。
    pub dragging_scrollbar: bool,
    /// 是否正在拖动缩放滑杆。
    pub dragging_zoom: bool,
    /// 拖动横向滚动条时，指针相对滑块左缘的偏移（像素）。
    pub scrollbar_grab: f32,
}

impl Default for TimelineView {
    fn default() -> Self {
        Self {
            playhead_secs: 0.0,
            px_per_sec: crate::ui::theme::layout::BASE_PX_PER_SEC,
            scroll_x: 0.0,
            selected_track: None,
            selected_clip: None,
            tool: TimelineTool::Select,
            snapping: true,
            scrubbing: false,
            dragging_scrollbar: false,
            dragging_zoom: false,
            scrollbar_grab: 0.0,
        }
    }
}

impl TimelineView {
    /// 当前缩放百分比（100% = 16 px/s）。
    pub fn zoom_percent(&self) -> f64 {
        self.px_per_sec / crate::ui::theme::layout::BASE_PX_PER_SEC * 100.0
    }
}

/// 时间线内容总宽度（像素）：项目时长对应宽度，末尾保留 80px 余量，且不小于可视宽度。
pub fn content_width(duration_secs: f64, px_per_sec: f64, viewport_w: f32) -> f32 {
    let content = (duration_secs.max(0.0) * px_per_sec) as f32 + 80.0;
    content.max(viewport_w.max(1.0))
}

/// 横向滚动条几何参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarMetrics {
    pub track_w: f32,
    pub thumb_w: f32,
    pub thumb_x: f32,
    pub max_scroll: f32,
}

/// 根据可视宽度、内容宽度与当前滚动偏移计算滚动条滑块位置。
pub fn scrollbar_metrics(track_w: f32, content_w: f32, scroll_x: f32) -> ScrollbarMetrics {
    let track_w = track_w.max(1.0);
    let content_w = content_w.max(track_w);
    let max_scroll = (content_w - track_w).max(0.0);
    let thumb_w = ((track_w / content_w) * track_w).clamp(32.0_f32.min(track_w), track_w);
    let travel = (track_w - thumb_w).max(0.0);
    let thumb_x = if max_scroll > 0.0 {
        (scroll_x.clamp(0.0, max_scroll) / max_scroll) * travel
    } else {
        0.0
    };
    ScrollbarMetrics {
        track_w,
        thumb_w,
        thumb_x,
        max_scroll,
    }
}

/// 缩放滑杆位置（0..=1，对数刻度）-> 每秒像素数。
pub fn slider_to_zoom(value: f32) -> f64 {
    use crate::ui::theme::layout::{MAX_PX_PER_SEC, MIN_PX_PER_SEC};
    let v = value.clamp(0.0, 1.0) as f64;
    MIN_PX_PER_SEC * (MAX_PX_PER_SEC / MIN_PX_PER_SEC).powf(v)
}

/// 每秒像素数 -> 缩放滑杆位置（0..=1）。
pub fn zoom_to_slider(px_per_sec: f64) -> f32 {
    use crate::ui::theme::layout::{MAX_PX_PER_SEC, MIN_PX_PER_SEC};
    let pps = px_per_sec.clamp(MIN_PX_PER_SEC, MAX_PX_PER_SEC);
    ((pps / MIN_PX_PER_SEC).ln() / (MAX_PX_PER_SEC / MIN_PX_PER_SEC).ln()) as f32
}

/// 刻度主间隔（秒）：保证主刻度间距不小于 120px。
pub fn major_tick_interval(px_per_sec: f64) -> f64 {
    const CANDIDATES: [f64; 12] = [
        1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
    ];
    for candidate in CANDIDATES {
        if candidate * px_per_sec >= 120.0 {
            return candidate;
        }
    }
    3600.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_slider_roundtrip() {
        for pps in [4.0, 16.0, 40.0, 320.0] {
            let back = slider_to_zoom(zoom_to_slider(pps));
            assert!((back - pps).abs() / pps < 1e-3, "pps={pps} back={back}");
        }
        assert!((slider_to_zoom(0.0) - 4.0).abs() < 1e-6);
        assert!((slider_to_zoom(1.0) - 320.0).abs() < 1e-3);
        // 基准缩放 16 px/s 位于滑杆约 31.6% 处（对数刻度）
        assert!((zoom_to_slider(16.0) - 0.3164).abs() < 1e-2);
    }

    #[test]
    fn scrollbar_metrics_behaviour() {
        // 内容比可视区域窄：无滚动，滑块占满
        let m = scrollbar_metrics(800.0, 800.0, 0.0);
        assert_eq!(m.max_scroll, 0.0);
        assert_eq!(m.thumb_w, 800.0);
        assert_eq!(m.thumb_x, 0.0);

        // 内容为两倍宽：滑块半宽，滚动到末尾时滑块贴右
        let m = scrollbar_metrics(800.0, 1600.0, 0.0);
        assert_eq!(m.thumb_w, 400.0);
        assert_eq!(m.thumb_x, 0.0);
        assert_eq!(m.max_scroll, 800.0);
        let m = scrollbar_metrics(800.0, 1600.0, 800.0);
        assert!((m.thumb_x - 400.0).abs() < 1e-3);
    }

    #[test]
    fn tick_interval_at_base_zoom() {
        // 16 px/s 时：主刻度 10s（160px），次刻度 2s（32px），与设计稿一致
        assert_eq!(major_tick_interval(16.0), 10.0);
        assert_eq!(major_tick_interval(4.0), 30.0);
        assert_eq!(major_tick_interval(320.0), 1.0);
    }
}
