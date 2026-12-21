//! 帧与时间换算（纯函数，便于单元测试）。
//!
//! 预览解码统一使用「项目帧率」作为输出帧率，因此任何一个毫秒时间点都可以
//! 映射到唯一的帧序号；帧序号再映射回时间时按四舍五入取整，保证
//! `frame -> time -> frame` 往返稳定。

/// 默认帧率（项目帧率无效时使用）。
pub const DEFAULT_FPS: f64 = 30.0;

/// 帧率换算为千分之一单位的整数，避免毫秒换算中的浮点累积误差。
///
/// 例如 29.97fps -> 29970，25fps -> 25000。
pub fn fps_milli(fps: f64) -> u32 {
    let value = if fps.is_finite() && fps > 0.5 {
        fps
    } else {
        DEFAULT_FPS
    };
    ((value * 1000.0).round() as u32).max(1)
}

/// 毫秒时间点对应的绝对帧序号（向下取整，负时间按 0 处理）。
pub fn frame_index_at(ms: i64, fps_milli: u32) -> i64 {
    let ms = ms.max(0) as i128;
    (ms * fps_milli.max(1) as i128 / 1_000_000) as i64
}

/// 帧序号对应的毫秒时间（向上取整到毫秒）。
///
/// 必须向上取整：24fps 下第 2 帧的真实时间是 83.33ms，取整到 83ms 会让
/// `frame_index_at` 又落回第 1 帧，导致逐帧前进时来回抖动。
pub fn frame_time_ms(index: i64, fps_milli: u32) -> i64 {
    let index = index.max(0) as i128;
    let fps = fps_milli.max(1) as i128;
    ((index * 1_000_000 + fps - 1) / fps) as i64
}

/// 逐帧移动播放头：先换算到帧序号，再前进 / 后退一帧。
///
/// 直接加减 `1000 / fps` 会累积误差（30fps 下 33ms 与 33.333ms 的差），
/// 因此必须走帧序号。
pub fn step_playhead(ms: i64, direction: i32, fps_milli: u32) -> i64 {
    let index = frame_index_at(ms, fps_milli);
    let next = if direction >= 0 {
        index + 1
    } else {
        (index - 1).max(0)
    };
    frame_time_ms(next, fps_milli)
}

/// 预览输出尺寸：按宽度上限等比缩放，宽高都取偶数。
///
/// 偶数尺寸可以避免部分缩放器 / 编码器给出意外的行对齐，
/// 也让每帧字节数等于 `宽 × 高 × 4`。
pub fn preview_size(src_width: u32, src_height: u32, max_width: u32) -> (u32, u32) {
    let src_width = src_width.max(2);
    let src_height = src_height.max(2);
    let max_width = max_width.max(2);

    if src_width <= max_width {
        (even(src_width), even(src_height))
    } else {
        let height = ((src_height as u64 * max_width as u64) / src_width as u64) as u32;
        (even(max_width), even(height))
    }
}

fn even(value: u32) -> u32 {
    value.max(2) & !1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_milli_handles_decimal_rates() {
        assert_eq!(fps_milli(30.0), 30_000);
        assert_eq!(fps_milli(29.97), 29_970);
        assert_eq!(fps_milli(23.976), 23_976);
        // 非法帧率回退默认值
        assert_eq!(fps_milli(0.0), 30_000);
        assert_eq!(fps_milli(f64::NAN), 30_000);
    }

    #[test]
    fn frame_index_rounds_down_and_clamps() {
        let fps = fps_milli(30.0);
        assert_eq!(frame_index_at(0, fps), 0);
        assert_eq!(frame_index_at(33, fps), 0);
        assert_eq!(frame_index_at(34, fps), 1);
        assert_eq!(frame_index_at(1_000, fps), 30);
        // 负时间按 0 处理
        assert_eq!(frame_index_at(-500, fps), 0);
    }

    #[test]
    fn frame_time_round_trips() {
        for fps in [
            fps_milli(24.0),
            fps_milli(25.0),
            fps_milli(30.0),
            fps_milli(60.0),
        ] {
            for index in [0, 1, 2, 29, 30, 1234] {
                let ms = frame_time_ms(index, fps);
                assert_eq!(
                    frame_index_at(ms, fps),
                    index,
                    "帧序号 {index} 在 {fps} 下往返失败（ms={ms}）"
                );
            }
        }
    }

    #[test]
    fn step_playhead_moves_exactly_one_frame() {
        let fps = fps_milli(30.0);
        assert_eq!(step_playhead(0, 1, fps), 34);
        assert_eq!(step_playhead(34, 1, fps), 67);
        assert_eq!(step_playhead(67, -1, fps), 34);
        // 后退不能越过 0
        assert_eq!(step_playhead(0, -1, fps), 0);
        // 非帧对齐的时间点也会对齐到帧网格
        assert_eq!(step_playhead(50, 1, fps), 67);
    }

    #[test]
    fn preview_size_caps_wide_sources() {
        assert_eq!(preview_size(3_840, 2_160, 1_920), (1_920, 1_080));
        assert_eq!(preview_size(1_920, 1_080, 1_920), (1_920, 1_080));
        assert_eq!(preview_size(1_280, 720, 1_920), (1_280, 720));
        assert_eq!(preview_size(640, 360, 1_920), (640, 360));
        // 奇数尺寸取偶数
        assert_eq!(preview_size(641, 361, 1_920), (640, 360));
    }
}
