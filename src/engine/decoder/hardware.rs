//! 硬件解码能力检测。
//!
//! 关键原则：**ffmpeg 报告支持某加速方式 ≠ 该加速方式真的可用**。
//! 因此这里除了读取 `ffmpeg -hwaccels` 列表，还会用真实素材做一次
//! 单帧解码，并从 verbose 日志中确认解码器实际输出的像素格式确实是
//! 硬件格式（`d3d11` / `cuda` / `qsv` …）。只有验证通过才会被标记为可用。

use std::path::Path;

use crate::engine::process::{first_line, hidden_command};

/// 受支持的硬件解码加速器，声明顺序即优先级。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HwAccel {
    /// NVIDIA NVDEC（ffmpeg 的 `cuda` 加速方式）。
    Nvdec,
    /// AMD AMF。
    Amf,
    /// Intel Quick Sync Video。
    Qsv,
    /// Windows D3D11VA。
    D3d11va,
}

impl HwAccel {
    /// 优先级：NVDEC → AMF → QSV → D3D11VA。
    pub const PRIORITY: [HwAccel; 4] =
        [HwAccel::Nvdec, HwAccel::Amf, HwAccel::Qsv, HwAccel::D3d11va];

    /// ffmpeg `-hwaccel` 参数值。
    pub fn id(self) -> &'static str {
        match self {
            HwAccel::Nvdec => "cuda",
            HwAccel::Amf => "amf",
            HwAccel::Qsv => "qsv",
            HwAccel::D3d11va => "d3d11va",
        }
    }

    /// 面向用户的名字。
    pub fn label(self) -> &'static str {
        match self {
            HwAccel::Nvdec => "NVDEC (CUDA)",
            HwAccel::Amf => "AMD AMF",
            HwAccel::Qsv => "Intel Quick Sync",
            HwAccel::D3d11va => "D3D11VA",
        }
    }

    /// 由 ffmpeg 参数值反查。
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "cuda" => Some(HwAccel::Nvdec),
            "amf" => Some(HwAccel::Amf),
            "qsv" => Some(HwAccel::Qsv),
            "d3d11va" => Some(HwAccel::D3d11va),
            _ => None,
        }
    }
}

/// 解析 `ffmpeg -hwaccels` 的输出（纯文本）。
pub fn parse_accel_list(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !line.ends_with(':'))
        .map(|line| line.to_ascii_lowercase())
        .collect()
}

/// 运行 `ffmpeg -hwaccels` 获取 ffmpeg 声称支持的加速方式。
pub fn list_accels(ffmpeg: &Path) -> Result<Vec<String>, String> {
    let output = hidden_command(ffmpeg)
        .args(["-nostdin", "-hide_banner", "-hwaccels"])
        .output()
        .map_err(|error| format!("无法运行 ffmpeg：{error}"))?;
    if !output.status.success() {
        return Err(first_line(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(parse_accel_list(&String::from_utf8_lossy(&output.stdout)))
}

/// 从 verbose 日志中提取解码器实际使用的像素格式。
///
/// ffmpeg 初始化解码器时会打印 `Reinit context to 640x368, pix_fmt: d3d11`，
/// 硬件解码时该值是 `d3d11` / `cuda` / `qsv` 等，软件解码时是 `yuv420p` 等。
/// 优先返回硬件格式；只有全是软件格式时才返回软件格式。
pub fn hw_pixel_format(log: &str) -> Option<String> {
    let mut software: Option<String> = None;
    for line in log.lines() {
        let Some(position) = line.find("pix_fmt: ") else {
            continue;
        };
        let value = line[position + "pix_fmt: ".len()..]
            .split(|character: char| character == ',' || character.is_whitespace())
            .next()
            .unwrap_or("")
            .trim();
        if value.is_empty() {
            continue;
        }
        if is_hardware_pix_fmt(value) {
            return Some(value.to_string());
        }
        software.get_or_insert_with(|| value.to_string());
    }
    software
}

/// 该像素格式是否代表帧驻留在显存中。
pub fn is_hardware_pix_fmt(format: &str) -> bool {
    matches!(
        format,
        "d3d11"
            | "d3d11va"
            | "d3d12"
            | "dxva2_vld"
            | "cuda"
            | "qsv"
            | "vaapi"
            | "vulkan"
            | "amf"
            | "opencl"
            | "videotoolbox"
            | "vdpau"
            | "mediacodec"
            | "drm_prime"
    )
}

/// 日志中是否出现硬件初始化失败的关键字。
pub fn hw_failure_reason(log: &str) -> Option<String> {
    const MARKERS: [&str; 8] = [
        "hardware device setup failed",
        "device creation failed",
        "no device available",
        "cannot load",
        "failed to initialise",
        "failed to initialize",
        "failed setup for format",
        "invalid device",
    ];
    for line in log.lines() {
        let lower = line.to_ascii_lowercase();
        if MARKERS.iter().any(|marker| lower.contains(marker)) {
            return Some(first_line(line));
        }
    }
    None
}

/// 用真实素材验证某个加速方式确实生效。
///
/// 返回验证证据（例如 `pix_fmt: cuda`），失败时返回可读的原因。
pub fn verify_accel(ffmpeg: &Path, accel: HwAccel, sample: &Path) -> Result<String, String> {
    let output = hidden_command(ffmpeg)
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "verbose",
            "-hwaccel",
            accel.id(),
        ])
        .arg("-i")
        .arg(sample)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(|error| format!("无法运行 ffmpeg：{error}"))?;

    let log = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let detail = hw_failure_reason(&log).unwrap_or_else(|| first_line(&log));
        return Err(if detail.is_empty() {
            format!("ffmpeg 退出码 {}", output.status)
        } else {
            detail
        });
    }
    if output.stdout.is_empty() {
        return Err("未输出任何画面".to_string());
    }
    if let Some(reason) = hw_failure_reason(&log) {
        return Err(reason);
    }

    match hw_pixel_format(&log) {
        Some(format) if is_hardware_pix_fmt(&format) => Ok(format!("pix_fmt: {format}")),
        Some(format) => Err(format!("解码回退到软件像素格式 {format}")),
        None => Err("日志中没有解码像素格式信息".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hwaccel_list() {
        let stdout = "Hardware acceleration methods:\ncuda\nvaapi\ndxva2\nqsv\nd3d11va\nopencl\nvulkan\nd3d12va\namf\n";
        let accels = parse_accel_list(stdout);
        assert_eq!(
            accels,
            vec!["cuda", "vaapi", "dxva2", "qsv", "d3d11va", "opencl", "vulkan", "d3d12va", "amf"]
        );
        assert!(accels.iter().any(|id| id == HwAccel::Nvdec.id()));
        assert!(accels.iter().any(|id| id == HwAccel::D3d11va.id()));
    }

    #[test]
    fn detects_hardware_pixel_format_in_log() {
        // 真实的 d3d11va / cuda 日志片段
        let d3d11 = "[h264 @ 0x1] Reinit context to 640x368, pix_fmt: d3d11\n";
        assert_eq!(hw_pixel_format(d3d11).as_deref(), Some("d3d11"));
        let cuda = "[h264 @ 0x1] Reinit context to 640x368, pix_fmt: cuda\n";
        assert_eq!(hw_pixel_format(cuda).as_deref(), Some("cuda"));
        let software = "[h264 @ 0x1] Reinit context to 640x368, pix_fmt: yuv420p\n";
        assert_eq!(hw_pixel_format(software).as_deref(), Some("yuv420p"));
        assert!(!is_hardware_pix_fmt("yuv420p"));
        assert!(is_hardware_pix_fmt("d3d11"));

        // 同时存在软件与硬件格式时，硬件格式优先
        let mixed = "[h264 @ 0x1] Reinit context to 640x368, pix_fmt: yuv420p\n[h264 @ 0x2] Reinit context to 640x368, pix_fmt: d3d11\n";
        assert_eq!(hw_pixel_format(mixed).as_deref(), Some("d3d11"));

        assert_eq!(hw_pixel_format(""), None);
    }

    #[test]
    fn spots_hardware_init_failures() {
        let qsv = "[h264_qsv @ 0x2] [dec:h264_qsv @ 0x3] Hardware device setup failed for decoder: Unknown\n";
        assert!(hw_failure_reason(qsv).is_some());
        let ok = "[h264 @ 0x1] Reinit context to 640x368, pix_fmt: cuda\n";
        assert!(hw_failure_reason(ok).is_none());
    }

    #[test]
    fn accel_round_trip() {
        for accel in HwAccel::PRIORITY {
            assert_eq!(HwAccel::from_id(accel.id()), Some(accel));
        }
        assert_eq!(HwAccel::from_id("vaapi"), None);
        assert_eq!(HwAccel::PRIORITY[0], HwAccel::Nvdec, "NVDEC 优先");
    }
}
