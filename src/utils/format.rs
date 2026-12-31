//! 文件大小、分辨率等展示格式化。

/// 将字节数格式化为易读大小（二进制单位）。
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// 分辨率：`1920 × 1080`。
pub fn format_resolution(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

/// 分辨率档位标签，用于素材卡片（如 `1080p`、`4K`）。
pub fn resolution_tier(width: u32, height: u32) -> String {
    let short = width.min(height);
    if short >= 2160 {
        "4K".to_string()
    } else if short >= 1440 {
        "2K".to_string()
    } else if short >= 1080 {
        "1080p".to_string()
    } else if short >= 720 {
        "720p".to_string()
    } else {
        format!("{width}×{height}")
    }
}

/// 码率：`12.4 Mbps`。
pub fn format_bitrate(bits_per_sec: u64) -> String {
    if bits_per_sec >= 1_000_000 {
        format!("{:.1} Mbps", bits_per_sec as f64 / 1_000_000.0)
    } else if bits_per_sec >= 1_000 {
        format!("{:.0} kbps", bits_per_sec as f64 / 1_000.0)
    } else {
        format!("{bits_per_sec} bps")
    }
}

/// 采样率：`48 kHz`。
pub fn format_sample_rate(hz: u32) -> String {
    if hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", hz as f64 / 1000.0)
    }
}

/// 声道布局：`立体声 2.0`。
pub fn format_channels(layout: Option<&str>, channels: u32) -> String {
    let name = match layout {
        Some(l) if l.eq_ignore_ascii_case("stereo") => "立体声".to_string(),
        Some(l) if l.eq_ignore_ascii_case("mono") => "单声道".to_string(),
        Some(l) if l.eq_ignore_ascii_case("5.1") => "环绕声 5.1".to_string(),
        _ => match channels {
            1 => "单声道".to_string(),
            2 => "立体声".to_string(),
            n => format!("{n} 声道"),
        },
    };
    if channels > 0 {
        format!("{name} {channels}.0")
    } else {
        name
    }
}

/// 编码名称美化：`h264` -> `H.264`。
pub fn pretty_codec(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "h264" => "H.264".to_string(),
        "hevc" | "h265" => "H.265".to_string(),
        "vp9" => "VP9".to_string(),
        "av1" => "AV1".to_string(),
        "aac" => "AAC".to_string(),
        "mp3" => "MP3".to_string(),
        "opus" => "Opus".to_string(),
        "flac" => "FLAC".to_string(),
        "pcm_s16le" => "PCM 16-bit".to_string(),
        other => other.to_uppercase(),
    }
}

/// 容器格式美化：`mov,mp4,m4a,3gp,3g2,mj2` -> `MP4`。
pub fn pretty_container(format_name: &str) -> String {
    let first = format_name.split(',').next().unwrap_or(format_name).trim();
    match first.to_ascii_lowercase().as_str() {
        "mov" | "mp4" => "MP4".to_string(),
        "matroska" | "webm" => "MKV / WebM".to_string(),
        "mp3" => "MP3".to_string(),
        "wav" => "WAV".to_string(),
        "flac" => "FLAC".to_string(),
        "aac" => "AAC".to_string(),
        "ogg" => "OGG".to_string(),
        other => other.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn tiers() {
        assert_eq!(resolution_tier(3840, 2160), "4K");
        assert_eq!(resolution_tier(1920, 1080), "1080p");
        assert_eq!(resolution_tier(1280, 720), "720p");
    }

    #[test]
    fn channels_and_codecs() {
        assert_eq!(format_channels(Some("stereo"), 2), "立体声 2.0");
        assert_eq!(pretty_codec("h264"), "H.264");
        assert_eq!(pretty_container("mov,mp4,m4a,3gp,3g2,mj2"), "MP4");
        assert_eq!(format_sample_rate(48000), "48 kHz");
    }
}
