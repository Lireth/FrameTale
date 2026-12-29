//! 播放时钟与时间定位的纯逻辑（与 UI 解耦，便于单元测试）。

use std::time::Duration;

/// 播放时钟的刷新间隔（约 60 Hz）。
pub const TICK_INTERVAL: Duration = Duration::from_millis(16);

/// 将时间限制在 `[0, duration]`。时长为 0 时恒为 0。
pub fn clamp_time(time: f64, duration: f64) -> f64 {
    if duration <= 0.0 || !time.is_finite() {
        0.0
    } else {
        time.clamp(0.0, duration)
    }
}

/// 推进播放头。
///
/// 返回 `(新时间, 是否仍在播放)`。到达结尾时返回 `(duration, false)`。
pub fn advance(current: f64, delta_secs: f64, duration: f64) -> (f64, bool) {
    if duration <= 0.0 {
        return (0.0, false);
    }
    let next = current + delta_secs.max(0.0);
    if next >= duration {
        (duration, false)
    } else {
        (next.max(0.0), true)
    }
}

/// 逐帧步进（`frames` 可为负），结果限制在 `[0, duration]`。
pub fn step_frames(current: f64, frames: i64, fps: f64, duration: f64) -> f64 {
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        30.0
    };
    let delta = frames as f64 / fps;
    clamp_time(current + delta, duration)
}

/// 吸附：若 `candidate` 距离某个吸附点不超过 `threshold_secs`，返回最近的吸附点，否则原样返回。
pub fn snap_time(candidate: f64, points: &[f64], threshold_secs: f64) -> f64 {
    let mut best: Option<(f64, f64)> = None;
    for &point in points {
        let dist = (candidate - point).abs();
        if dist <= threshold_secs && best.is_none_or(|(_, best_dist)| dist < best_dist) {
            best = Some((point, dist));
        }
    }
    best.map(|(point, _)| point).unwrap_or(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_stops_at_end() {
        assert_eq!(advance(0.0, 0.5, 10.0), (0.5, true));
        assert_eq!(advance(9.9, 0.5, 10.0), (10.0, false));
        assert_eq!(advance(0.0, 0.5, 0.0), (0.0, false));
    }

    #[test]
    fn frame_stepping_clamps() {
        let t = step_frames(0.0, 1, 30.0, 10.0);
        assert!((t - 1.0 / 30.0).abs() < 1e-9);
        assert_eq!(step_frames(0.0, -1, 30.0, 10.0), 0.0);
        assert_eq!(step_frames(10.0, 1, 30.0, 10.0), 10.0);
    }

    #[test]
    fn snapping_picks_nearest_within_threshold() {
        let points = [0.0, 5.0, 10.0];
        assert_eq!(snap_time(5.1, &points, 0.3), 5.0);
        assert_eq!(snap_time(7.0, &points, 0.3), 7.0);
        assert_eq!(snap_time(0.1, &points, 0.3), 0.0);
    }
}
