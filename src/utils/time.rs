//! 时间码与时间格式化工具。

/// 将秒数格式化为 `HH:MM:SS:FF` 时间码。
///
/// `fps` 会四舍五入到整数帧率用于帧位计算（例如 29.97 -> 30）。
pub fn format_timecode(secs: f64, fps: f64) -> String {
    let fps_i = fps.round().max(1.0) as u64;
    let secs = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        0.0
    };
    let total_frames = (secs * fps_i as f64).round() as u64;
    let frames = total_frames % fps_i;
    let total_secs = total_frames / fps_i;
    let s = total_secs % 60;
    let m = (total_secs / 60) % 60;
    let h = total_secs / 3600;
    format!("{h:02}:{m:02}:{s:02}:{frames:02}")
}

/// 将秒数格式化为 `MM:SS`（超过 1 小时则为 `HH:MM:SS`），用于素材卡片等紧凑场景。
pub fn format_duration_short(secs: f64) -> String {
    let secs = if secs.is_finite() && secs > 0.0 {
        secs
    } else {
        0.0
    };
    let total = secs.round() as u64;
    let s = total % 60;
    let m = (total / 60) % 60;
    let h = total / 3600;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// 时间线刻度标签：`MM:SS`，超过 1 小时后为 `HH:MM:SS`。
pub fn format_ruler_label(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let s = total % 60;
    let m = (total / 60) % 60;
    let h = total / 3600;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// 帧率显示：整数帧率不带小数，小数帧率保留两位。
pub fn format_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{} fps", fps.round() as i64)
    } else {
        format!("{fps:.2} fps")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecode_zero() {
        assert_eq!(format_timecode(0.0, 30.0), "00:00:00:00");
    }

    #[test]
    fn timecode_frames_and_hours() {
        assert_eq!(format_timecode(36.4, 30.0), "00:00:36:12");
        assert_eq!(format_timecode(3661.5, 30.0), "01:01:01:15");
    }

    #[test]
    fn timecode_negative_and_nan_is_clamped() {
        assert_eq!(format_timecode(-5.0, 30.0), "00:00:00:00");
        assert_eq!(format_timecode(f64::NAN, 30.0), "00:00:00:00");
    }

    #[test]
    fn short_duration() {
        assert_eq!(format_duration_short(12.2), "00:12");
        assert_eq!(format_duration_short(72.0), "01:12");
        assert_eq!(format_duration_short(3725.0), "01:02:05");
    }

    #[test]
    fn fps_formatting() {
        assert_eq!(format_fps(30.0), "30 fps");
        assert_eq!(format_fps(29.97), "29.97 fps");
    }
}
