//! 时间与时间码工具。
//!
//! 项目内部统一使用毫秒（`i64`）作为时间基准，展示层再按帧率换算为时间码。

/// 每秒毫秒数。
pub const MS_PER_SECOND: i64 = 1_000;

/// 拆分秒数为时分秒。
fn split_seconds(total_seconds: i64) -> (i64, i64, i64) {
    let total_seconds = total_seconds.max(0);
    (
        total_seconds / 3_600,
        (total_seconds / 60) % 60,
        total_seconds % 60,
    )
}

/// 格式化为专业时间码 `HH:MM:SS:FF`。
pub fn format_timecode(ms: i64, fps: f64) -> String {
    let ms = ms.max(0);
    let total_seconds = ms / MS_PER_SECOND;
    let (hours, minutes, seconds) = split_seconds(total_seconds);

    let fps = if fps.is_finite() && fps >= 1.0 {
        fps
    } else {
        30.0
    };
    let frames_in_second = fps.round().max(1.0) as i64;
    let frames = ((ms % MS_PER_SECOND) as f64 / MS_PER_SECOND as f64 * fps).floor() as i64;
    let frames = frames.clamp(0, frames_in_second - 1);

    format!("{hours:02}:{minutes:02}:{seconds:02}:{frames:02}")
}

/// 格式化为时钟样式 `MM:SS`（超过一小时时为 `H:MM:SS`）。
pub fn format_clock(ms: i64) -> String {
    let (hours, minutes, seconds) = split_seconds(ms.max(0) / MS_PER_SECOND);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// 格式化为素材时长 `MM:SS`，未知时长返回 `--:--`。
pub fn format_duration(ms: i64) -> String {
    if ms <= 0 {
        return "--:--".to_string();
    }
    format_clock(ms)
}

/// 时间线刻度标签，按缩放级别在 `MM:SS` 与 `H:MM:SS` 之间切换。
pub fn format_ruler_label(ms: i64) -> String {
    let (hours, minutes, seconds) = split_seconds(ms.max(0) / MS_PER_SECOND);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecode_uses_frames() {
        assert_eq!(format_timecode(0, 30.0), "00:00:00:00");
        assert_eq!(format_timecode(36_400, 30.0), "00:00:36:12");
        assert_eq!(format_timecode(225_200, 30.0), "00:03:45:06");
    }

    #[test]
    fn clock_formats_hours() {
        assert_eq!(format_clock(0), "00:00");
        assert_eq!(format_clock(72_000), "01:12");
        assert_eq!(format_clock(3_725_000), "1:02:05");
    }

    #[test]
    fn unknown_duration_is_dashed() {
        assert_eq!(format_duration(0), "--:--");
        assert_eq!(format_duration(12_000), "00:12");
    }
}
