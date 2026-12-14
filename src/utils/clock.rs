/// 当前 Unix 时间（毫秒）。
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 将毫秒时间戳格式化为 `YYYY-MM-DD HH:MM`（本地时区由系统决定，这里使用 UTC 偏移无关的简易换算）。
pub fn format_timestamp(ms: u64) -> String {
    let total_seconds = (ms / 1000) as i64;
    let days = total_seconds / 86_400;
    let seconds_of_day = total_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day / 60) % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// 相对时间描述（`刚刚` / `3 分钟前` / `2 小时前` / `3 天前`）。
///
/// 用于自动保存恢复等场景：不依赖时区换算，也不需要在界面里解释 UTC。
pub fn format_relative_time(ms: u64) -> String {
    let now = now_ms();
    let elapsed = now.saturating_sub(ms);
    match elapsed {
        0..=59_999 => "刚刚".to_string(),
        60_000..=3_599_999 => format!("{} 分钟前", elapsed / 60_000),
        3_600_000..=86_399_999 => format!("{} 小时前", elapsed / 3_600_000),
        _ => format!("{} 天前", elapsed / 86_400_000),
    }
}

/// Howard Hinnant 的 `civil_from_days` 算法，避免引入日期库。
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_epoch() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00");
        assert_eq!(format_timestamp(1_700_000_000_000), "2023-11-14 22:13");
    }

    #[test]
    fn relative_time_scales() {
        let now = now_ms();
        assert_eq!(format_relative_time(now), "刚刚");
        assert_eq!(format_relative_time(now - 5 * 60_000), "5 分钟前");
        assert_eq!(format_relative_time(now - 3 * 3_600_000), "3 小时前");
        assert_eq!(format_relative_time(now - 2 * 86_400_000), "2 天前");
        // 未来时间（时钟回拨）不应出现负数
        assert_eq!(format_relative_time(now + 60_000), "刚刚");
    }
}
