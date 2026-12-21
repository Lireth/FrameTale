//! ffmpeg `-progress pipe:1` 输出解析。
//!
//! ffmpeg 每约 0.5 秒输出一组 `key=value`，以 `progress=continue|end` 结束一块。
//! 时间字段有三种形态，按可靠性依次取用：
//! `out_time_us`（微秒）→ `out_time`（`HH:MM:SS.ffffff`）→ `out_time_ms`。
//!
//! 注意：`out_time_ms` 在 ffmpeg 中实际也是**微秒**（历史遗留），
//! 因此仅在缺少前两者时才使用，并按微秒换算。

/// 一个进度块的解析结果。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RawProgress {
    pub processed_ms: Option<i64>,
    pub frame: Option<u64>,
    pub fps: Option<f64>,
    pub speed: Option<f64>,
    pub finished: bool,
}

/// 多行累积解析器。
#[derive(Debug, Default)]
pub struct ProgressParser {
    out_time_us: Option<i64>,
    out_time_clock: Option<i64>,
    out_time_ms: Option<i64>,
    frame: Option<u64>,
    fps: Option<f64>,
    speed: Option<f64>,
}

impl ProgressParser {
    /// 解析一行；遇到 `progress=` 时返回本块结果。
    pub fn push_line(&mut self, line: &str) -> Option<RawProgress> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        let value = value.trim();

        match key.trim() {
            "frame" => self.frame = value.parse::<u64>().ok(),
            "fps" => self.fps = value.parse::<f64>().ok().filter(|fps| fps.is_finite()),
            "speed" => self.speed = parse_speed(value),
            "out_time_us" => self.out_time_us = value.parse::<i64>().ok(),
            "out_time_ms" => self.out_time_ms = value.parse::<i64>().ok(),
            "out_time" => self.out_time_clock = parse_clock(value),
            "progress" => {
                let processed_ms = self
                    .out_time_us
                    .map(|us| us / 1_000)
                    .or(self.out_time_clock)
                    .or_else(|| self.out_time_ms.map(|us| us / 1_000));
                let result = RawProgress {
                    processed_ms,
                    frame: self.frame,
                    fps: self.fps,
                    speed: self.speed,
                    finished: value == "end",
                };
                self.reset();
                return Some(result);
            }
            _ => {}
        }
        None
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

fn parse_speed(value: &str) -> Option<f64> {
    let value = value.trim().trim_end_matches('x');
    value.parse::<f64>().ok().filter(|speed| speed.is_finite())
}

/// 解析 `HH:MM:SS.ffffff`（也接受不带小时的形式）。
fn parse_clock(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() || value.starts_with('-') {
        return None;
    }
    let mut parts = value.split(':').collect::<Vec<_>>();
    if parts.len() > 3 || parts.is_empty() {
        return None;
    }
    while parts.len() < 3 {
        parts.insert(0, "0");
    }
    let hours = parts[0].parse::<f64>().ok()?;
    let minutes = parts[1].parse::<f64>().ok()?;
    let seconds = parts[2].parse::<f64>().ok()?;
    if !(hours.is_finite() && minutes.is_finite() && seconds.is_finite()) {
        return None;
    }
    Some(((hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_block_uses_microseconds() {
        let mut parser = ProgressParser::default();
        let lines = [
            "frame=120",
            "fps=59.94",
            "out_time_us=4000000",
            "out_time_ms=4000000",
            "out_time=00:00:04.000000",
            "speed=1.25x",
            "progress=continue",
        ];
        let mut result = None;
        for line in lines {
            if let Some(value) = parser.push_line(line) {
                result = Some(value);
            }
        }
        let result = result.expect("应在 progress 行返回结果");
        assert_eq!(result.processed_ms, Some(4_000));
        assert_eq!(result.frame, Some(120));
        assert!((result.fps.unwrap() - 59.94).abs() < 0.001);
        assert!((result.speed.unwrap() - 1.25).abs() < 0.001);
        assert!(!result.finished);
    }

    #[test]
    fn clock_is_used_when_microseconds_are_missing() {
        let mut parser = ProgressParser::default();
        assert_eq!(parser.push_line("out_time=00:01:02.500000"), None);
        let result = parser.push_line("progress=end").unwrap();
        assert_eq!(result.processed_ms, Some(62_500));
        assert!(result.finished);
    }

    #[test]
    fn out_time_ms_is_treated_as_microseconds() {
        let mut parser = ProgressParser::default();
        parser.push_line("out_time_ms=2500000");
        let result = parser.push_line("progress=continue").unwrap();
        assert_eq!(result.processed_ms, Some(2_500));
    }

    #[test]
    fn speed_na_is_ignored() {
        let mut parser = ProgressParser::default();
        parser.push_line("speed=N/A");
        let result = parser.push_line("progress=continue").unwrap();
        assert_eq!(result.speed, None);
    }

    #[test]
    fn malformed_lines_are_ignored() {
        let mut parser = ProgressParser::default();
        assert_eq!(parser.push_line("no equals sign"), None);
        assert_eq!(parser.push_line("frame=abc"), None);
        let result = parser.push_line("progress=continue").unwrap();
        assert_eq!(result.frame, None);
        assert_eq!(result.processed_ms, None);
    }

    #[test]
    fn parser_resets_between_blocks() {
        let mut parser = ProgressParser::default();
        parser.push_line("frame=10");
        parser.push_line("progress=continue");
        let result = parser.push_line("progress=continue").unwrap();
        assert_eq!(result.frame, None);
    }
}
