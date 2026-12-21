//! 导出任务：启动 ffmpeg、解析进度、取消、清理临时文件并调用 ffprobe 校验。
//!
//! 线程模型：
//! - 一个后台线程负责整个任务（启动进程、轮询退出、取消、校验）；
//! - stdout / stderr 各由一个读取线程消费，避免管道写满导致 ffmpeg 阻塞；
//! - 进度通过 `mpsc` 事件交给 UI，UI 线程不做任何阻塞调用。
//!
//! 输出先写到 `<名称>.partial.mp4`，只有编码成功并通过校验前置条件后才替换目标文件，
//! 因此中途失败 / 取消不会留下半个可播放文件，也不会破坏已有文件。

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::engine::export::filter::{self, FilterGraph};
use crate::engine::export::hardware::{self, EncoderProbe};
use crate::engine::export::progress::{ProgressParser, RawProgress};
use crate::engine::export::{
    verify, ExportProgress, ExportReport, ExportSettings, ExportStage, VideoEncoder,
};
use crate::engine::probe::Ffprobe;
use crate::engine::process::hidden_command;
use crate::engine::render_plan::RenderPlan;
use crate::engine::thumbnail::Ffmpeg;
use crate::utils::paths::normalize_key;

/// 导出任务事件。
#[derive(Clone, Debug)]
pub enum ExportEvent {
    /// 开始使用某个编码器（`note` 说明是否由硬件回退而来）。
    Started {
        encoder: VideoEncoder,
        note: Option<String>,
    },
    /// 编码进度。
    Progress(ExportProgress),
    /// 编码完成，正在校验。
    Verifying,
    /// 任务成功结束（校验结果可能仍有未通过项）。
    Finished(Box<ExportReport>),
    /// 任务失败。
    Failed { stage: ExportStage, error: String },
    /// 用户取消。
    Cancelled,
}

/// 启动导出所需的全部输入。
pub struct ExportRequest {
    pub plan: RenderPlan,
    pub settings: ExportSettings,
    pub output: PathBuf,
    pub allow_overwrite: bool,
    /// 已检测的编码器；为空时在任务线程内检测。
    pub probes: Vec<EncoderProbe>,
}

/// 一个正在运行的导出任务。
pub struct ExportJob {
    rx: Receiver<ExportEvent>,
    cancel: Arc<AtomicBool>,
    output: PathBuf,
    handle: Option<JoinHandle<()>>,
}

impl ExportJob {
    /// 取出一个已产生的事件（没有则返回 `None`）。
    pub fn try_recv(&self) -> Option<ExportEvent> {
        self.rx.try_recv().ok()
    }

    /// 请求取消：任务线程会终止 ffmpeg 并清理临时文件。
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// 任务线程是否已经结束（可能仍有事件待取）。
    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .map(|handle| handle.is_finished())
            .unwrap_or(true)
    }

    /// 阻塞等待任务结束（仅供验收测试，UI 使用 `try_recv`）。
    #[cfg(test)]
    pub fn wait_blocking(mut self) -> Result<ExportReport, String> {
        let mut result = Err("导出线程意外结束".to_string());
        while let Ok(event) = self.rx.recv() {
            match event {
                ExportEvent::Finished(report) => {
                    result = Ok(*report);
                    break;
                }
                ExportEvent::Failed { error, .. } => {
                    result = Err(error);
                    break;
                }
                ExportEvent::Cancelled => {
                    result = Err("导出已取消".to_string());
                    break;
                }
                _ => {}
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        result
    }
}

impl Drop for ExportJob {
    fn drop(&mut self) {
        // 任务仍在运行时请求取消，避免 ffmpeg 变成孤儿进程。
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl std::fmt::Debug for ExportJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportJob")
            .field("output", &self.output)
            .field("running", &self.handle.is_some())
            .finish()
    }
}

/// 启动导出任务。
pub fn start(
    ffmpeg: Ffmpeg,
    ffprobe: Option<Ffprobe>,
    request: ExportRequest,
) -> Result<ExportJob, String> {
    request.settings.validate()?;
    if request.plan.duration_ms <= 0 {
        return Err("时间线为空，无法导出".to_string());
    }
    if request.output.as_os_str().is_empty() {
        return Err("请先选择输出位置".to_string());
    }
    if request.output.is_dir() {
        return Err("输出路径是一个目录，请选择文件".to_string());
    }
    if request.output.exists() && !request.allow_overwrite {
        return Err("输出文件已存在，请确认是否覆盖".to_string());
    }

    // 输出文件绝不能与素材或项目文件相同。
    let output_key = normalize_key(&request.output);
    for (_, clip) in request.plan.video_clips() {
        if normalize_key(&clip.path) == output_key {
            return Err(format!("输出路径不能与素材文件相同：{}", clip.name));
        }
    }
    for source in &request.plan.audio {
        if normalize_key(&source.clip.path) == output_key {
            return Err(format!("输出路径不能与素材文件相同：{}", source.clip.name));
        }
    }

    if let Some(parent) = request.output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建输出目录失败：{error}"))?;
        }
    }

    let part = partial_path(&request.output);
    let _ = std::fs::remove_file(&part);

    let output = request.output.clone();
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel.clone();

    let handle = thread::Builder::new()
        .name("frametale-export".to_string())
        .spawn(move || {
            if let Err((stage, error)) = run(ffmpeg, ffprobe, request, &tx, &cancel_for_thread) {
                let _ = tx.send(ExportEvent::Failed { stage, error });
            }
        })
        .map_err(|error| format!("无法创建导出线程：{error}"))?;

    Ok(ExportJob {
        rx,
        cancel,
        output,
        handle: Some(handle),
    })
}

type RunError = (ExportStage, String);

fn run(
    ffmpeg: Ffmpeg,
    ffprobe: Option<Ffprobe>,
    request: ExportRequest,
    tx: &Sender<ExportEvent>,
    cancel: &AtomicBool,
) -> Result<(), RunError> {
    let started_at = Instant::now();
    if cancel.load(Ordering::SeqCst) {
        let _ = tx.send(ExportEvent::Cancelled);
        return Ok(());
    }
    let plan = request.plan;
    let settings = request.settings;
    let output = request.output;
    let part = partial_path(&output);

    let probes = if request.probes.is_empty() {
        hardware::detect_cached(&ffmpeg)
    } else {
        request.probes
    };
    let candidates = hardware::select(&probes, settings.prefer_hardware);
    if candidates.is_empty() {
        return Err((
            ExportStage::Preparing,
            format!("没有可用的 H.264 编码器：{}", hardware::summary(&probes)),
        ));
    }

    let graph = filter::build(&plan, &settings).map_err(|error| (ExportStage::Preparing, error))?;
    for input in &graph.inputs {
        if !input.path.is_file() {
            return Err((
                ExportStage::Preparing,
                format!("输入文件不存在：{}", input.path.to_string_lossy()),
            ));
        }
    }

    let mut fallback_reason: Option<String> = None;
    let mut pending_note: Option<String> = None;
    let mut chosen: Option<VideoEncoder> = None;
    let mut last_error = String::new();

    for encoder in candidates {
        if cancel.load(Ordering::SeqCst) {
            let _ = tx.send(ExportEvent::Cancelled);
            return Ok(());
        }
        let _ = std::fs::remove_file(&part);
        let _ = tx.send(ExportEvent::Started {
            encoder,
            note: pending_note.take(),
        });

        match encode_once(
            &ffmpeg, &graph, &plan, &settings, encoder, &part, tx, cancel, started_at,
        ) {
            EncodeOutcome::Success => {
                chosen = Some(encoder);
                break;
            }
            EncodeOutcome::Cancelled => {
                let _ = std::fs::remove_file(&part);
                let _ = tx.send(ExportEvent::Cancelled);
                return Ok(());
            }
            EncodeOutcome::Failed { detail, progressed } => {
                let _ = std::fs::remove_file(&part);
                last_error = format!("{}：{detail}", encoder.label());
                tracing::warn!(
                    encoder = encoder.label(),
                    progressed,
                    detail = %detail,
                    "导出编码失败"
                );
                // 仅「硬件编码器在产生任何进度之前就失败」视为初始化失败并回退；
                // 中途失败（显存耗尽、设备丢失）如实报错，不掩盖问题。
                if encoder.is_hardware() && !progressed {
                    let reason = format!("{} 初始化失败，已回退软件编码", encoder.label());
                    pending_note = Some(reason.clone());
                    fallback_reason = Some(reason);
                    continue;
                }
                return Err((ExportStage::Encoding, last_error));
            }
        }
    }

    let Some(encoder) = chosen else {
        return Err((
            ExportStage::Encoding,
            format!("所有编码器均失败：{last_error}"),
        ));
    };

    // 替换目标文件：只有确认可以覆盖时才删除旧文件。
    if output.exists() {
        if !request.allow_overwrite {
            let _ = std::fs::remove_file(&part);
            return Err((
                ExportStage::Encoding,
                "输出文件已存在，已取消写入".to_string(),
            ));
        }
        std::fs::remove_file(&output).map_err(|error| {
            let _ = std::fs::remove_file(&part);
            (ExportStage::Encoding, format!("无法覆盖已有文件：{error}"))
        })?;
    }
    std::fs::rename(&part, &output).map_err(|error| {
        let _ = std::fs::remove_file(&part);
        (ExportStage::Encoding, format!("写入输出文件失败：{error}"))
    })?;

    let _ = tx.send(ExportEvent::Verifying);
    let verify_report = verify::verify(ffprobe.as_ref(), &output, &plan, &settings);
    let file_size = std::fs::metadata(&output)
        .map(|meta| meta.len())
        .unwrap_or(0);

    let report = ExportReport {
        output,
        encoder,
        used_fallback: fallback_reason.is_some(),
        fallback_reason,
        duration_ms: plan.duration_ms,
        file_size,
        elapsed_ms: started_at.elapsed().as_millis() as u64,
        verify: verify_report,
        warnings: plan.warnings,
    };
    let _ = tx.send(ExportEvent::Finished(Box::new(report)));
    Ok(())
}

enum EncodeOutcome {
    Success,
    Cancelled,
    Failed { detail: String, progressed: bool },
}

#[allow(clippy::too_many_arguments)]
fn encode_once(
    ffmpeg: &Ffmpeg,
    graph: &FilterGraph,
    plan: &RenderPlan,
    settings: &ExportSettings,
    encoder: VideoEncoder,
    part: &Path,
    tx: &Sender<ExportEvent>,
    cancel: &AtomicBool,
    started_at: Instant,
) -> EncodeOutcome {
    let mut command = build_command(ffmpeg, graph, plan, settings, encoder, part);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return EncodeOutcome::Failed {
                detail: format!("无法启动 ffmpeg：{error}"),
                progressed: false,
            }
        }
    };

    let (progress_tx, progress_rx) = mpsc::channel::<RawProgress>();
    let stdout_reader = child.stdout.take().map(|stdout| {
        thread::spawn(move || {
            let mut parser = ProgressParser::default();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(raw) = parser.push_line(&line) {
                    if progress_tx.send(raw).is_err() {
                        break;
                    }
                }
            }
        })
    });

    let stderr_lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let stderr_reader = child.stderr.take().map(|stderr| {
        let lines = stderr_lines.clone();
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut guard = lines.lock().unwrap_or_else(|poison| poison.into_inner());
                if guard.len() >= 80 {
                    guard.remove(0);
                }
                guard.push(line);
            }
        })
    });

    let mut progressed = false;
    let mut last_emit: Option<Instant> = None;
    let mut cancel_sent = false;
    let mut cancelled = false;
    let mut wait_error: Option<String> = None;

    let status = loop {
        if cancel.load(Ordering::SeqCst) && !cancel_sent {
            cancel_sent = true;
            cancelled = true;
            let _ = child.kill();
        }

        while let Ok(raw) = progress_rx.try_recv() {
            if raw.processed_ms.unwrap_or(0) > 0 || raw.frame.unwrap_or(0) > 0 {
                progressed = true;
            }
            let should_emit = last_emit
                .map(|last| last.elapsed() >= Duration::from_millis(120))
                .unwrap_or(true)
                || raw.finished;
            if !should_emit {
                continue;
            }
            last_emit = Some(Instant::now());
            let processed = raw.processed_ms.unwrap_or(0).clamp(0, plan.duration_ms);
            let _ = tx.send(ExportEvent::Progress(ExportProgress {
                stage: ExportStage::Encoding,
                processed_ms: processed,
                total_ms: plan.duration_ms,
                frame: raw.frame.unwrap_or(0),
                fps: raw.fps.unwrap_or(0.0),
                speed: raw.speed.unwrap_or(0.0),
                encoder: Some(encoder),
                message: String::new(),
            }));
        }

        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => thread::sleep(Duration::from_millis(60)),
            Err(error) => {
                let _ = child.kill();
                wait_error = Some(format!("等待 ffmpeg 进程失败：{error}"));
                break None;
            }
        }
    };

    if let Some(handle) = stdout_reader {
        let _ = handle.join();
    }
    if let Some(handle) = stderr_reader {
        let _ = handle.join();
    }

    if let Some(error) = wait_error {
        return EncodeOutcome::Failed {
            detail: error,
            progressed,
        };
    }

    // 退出前可能还有最后一批进度。
    while let Ok(raw) = progress_rx.try_recv() {
        if raw.processed_ms.unwrap_or(0) > 0 {
            progressed = true;
        }
    }

    if cancelled {
        return EncodeOutcome::Cancelled;
    }

    let Some(status) = status else {
        return EncodeOutcome::Failed {
            detail: "ffmpeg 未返回退出状态".to_string(),
            progressed,
        };
    };

    let size = std::fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
    if status.success() && size > 0 {
        let _ = tx.send(ExportEvent::Progress(ExportProgress {
            stage: ExportStage::Encoding,
            processed_ms: plan.duration_ms,
            total_ms: plan.duration_ms,
            frame: 0,
            fps: 0.0,
            speed: 0.0,
            encoder: Some(encoder),
            message: format!("编码完成 · {:.1}s", started_at.elapsed().as_secs_f32()),
        }));
        return EncodeOutcome::Success;
    }

    let detail = {
        let guard = stderr_lines
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        stderr_tail(&guard)
    };
    let detail = if detail.is_empty() {
        match status.code() {
            Some(code) => format!("ffmpeg 退出码 {code}"),
            None => "ffmpeg 异常终止".to_string(),
        }
    } else {
        detail
    };
    EncodeOutcome::Failed { detail, progressed }
}

fn build_command(
    ffmpeg: &Ffmpeg,
    graph: &FilterGraph,
    plan: &RenderPlan,
    settings: &ExportSettings,
    encoder: VideoEncoder,
    part: &Path,
) -> Command {
    let mut command = hidden_command(&ffmpeg.path);
    command
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-progress")
        .arg("pipe:1")
        .arg("-nostats");

    let fps = if (settings.fps - settings.fps.round()).abs() < 0.001 {
        format!("{:.0}", settings.fps)
    } else {
        format!("{:.3}", settings.fps)
    };

    for input in &graph.inputs {
        if input.is_image {
            command
                .arg("-loop")
                .arg("1")
                .arg("-framerate")
                .arg(&fps)
                .arg("-t")
                .arg(filter::seconds(input.duration_ms))
                .arg("-i")
                .arg(&input.path);
        } else {
            if input.seek_ms > 0 {
                command.arg("-ss").arg(filter::seconds(input.seek_ms));
            }
            command
                .arg("-t")
                .arg(filter::seconds(input.duration_ms))
                .arg("-i")
                .arg(&input.path);
        }
    }

    command
        .arg("-filter_complex")
        .arg(&graph.graph)
        .arg("-map")
        .arg("[vout]");
    if graph.has_audio {
        command.arg("-map").arg("[aout]");
    }

    command.args(filter::encoder_args(encoder, settings));
    if graph.has_audio {
        command.args(filter::audio_args(plan));
    }

    command
        .arg("-movflags")
        .arg("+faststart")
        .arg("-t")
        .arg(filter::seconds(plan.duration_ms))
        .arg("-y")
        .arg(part)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    command
}

/// 临时输出路径：与目标同目录，保留 `.mp4` 扩展名以便 ffmpeg 选择封装器。
pub fn partial_path(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".to_string());
    output.with_file_name(format!("{stem}.partial.mp4"))
}

/// 取 stderr 末尾几行，作为错误提示。
fn stderr_tail(lines: &[String]) -> String {
    let mut tail: Vec<String> = lines
        .iter()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(3)
        .map(|line| line.trim().chars().take(400).collect())
        .collect();
    tail.reverse();
    tail.join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::export::run_blocking;
    use crate::engine::probe::Ffprobe;
    use crate::media::model::{MediaAsset, MediaKind, MediaLibrary};
    use crate::project::model::ProjectSettings;
    use crate::timeline::model::{Clip, Timeline};
    use std::path::Path;
    use uuid::Uuid;

    #[test]
    fn partial_path_keeps_mp4_extension() {
        assert_eq!(
            partial_path(Path::new(r"D:\导出\成片.mp4")),
            PathBuf::from(r"D:\导出\成片.partial.mp4")
        );
        assert_eq!(
            partial_path(Path::new(r"D:\导出\成片")),
            PathBuf::from(r"D:\导出\成片.partial.mp4")
        );
    }

    #[test]
    fn stderr_tail_prefers_last_lines() {
        let lines = vec![
            "first".to_string(),
            "error: 编码器初始化失败".to_string(),
            String::new(),
            "Conversion failed".to_string(),
        ];
        let tail = stderr_tail(&lines);
        assert!(tail.contains("Conversion failed"));
        assert!(tail.contains("初始化失败"));
    }

    #[test]
    fn overwrite_is_refused_before_spawning() {
        let dir = std::env::temp_dir().join(format!("frametale-job-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("成片.mp4");
        std::fs::write(&output, b"existing").unwrap();

        let request = ExportRequest {
            plan: crate::engine::render_plan::RenderPlan {
                sample_rate: 48_000,
                channels: 2,
                duration_ms: 1_000,
                layers: Vec::new(),
                audio: Vec::new(),
                warnings: Vec::new(),
            },
            settings: ExportSettings::for_project(&ProjectSettings::default()),
            output: output.clone(),
            allow_overwrite: false,
            probes: Vec::new(),
        };
        let error = start(
            Ffmpeg {
                path: PathBuf::from("ffmpeg.exe"),
            },
            None,
            request,
        )
        .expect_err("已存在的输出必须被拒绝");
        assert!(error.contains("已存在"), "{error}");
        assert!(output.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 取消导出：真实启动编码后立刻取消，验证
    /// 1) 收到 Cancelled 事件；2) 临时文件被清理；3) 目标文件未被创建；4) 线程正常退出。
    ///
    /// 需要 `FRAMETALE_CANCEL_FIXTURE=<视频文件>`；未设置时跳过。
    #[test]
    fn cancel_cleans_partial_and_reports_cancelled() {
        let Ok(fixture) = std::env::var("FRAMETALE_CANCEL_FIXTURE") else {
            return;
        };
        let path = PathBuf::from(&fixture);
        assert!(path.is_file(), "素材不存在：{fixture}");
        let Some(ffmpeg) = Ffmpeg::detect() else {
            eprintln!("未检测到 ffmpeg，跳过取消验收");
            return;
        };
        let Some(probe) = Ffprobe::detect() else {
            eprintln!("未检测到 ffprobe，跳过取消验收");
            return;
        };
        let data = probe.probe(&path).expect("ffprobe 应能读取素材");
        let duration = data.duration_ms.unwrap_or(3_000);

        let mut media = MediaLibrary::new();
        let asset = MediaAsset {
            id: Uuid::new_v4(),
            name: "取消验收".to_string(),
            path: path.clone(),
            kind: MediaKind::Video,
            duration_ms: Some(duration),
            width: data.width,
            height: data.height,
            fps: data.fps,
            video_codec: data.video_codec,
            audio_codec: data.audio_codec,
            sample_rate: data.sample_rate,
            channels: data.channels,
            file_size: std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0),
            source_modified_ms: 0,
            imported_at_ms: 0,
            missing: false,
            thumbnail: None,
            note: None,
        };
        media.add_all([asset.clone()]);

        let mut timeline = Timeline::new_default();
        let mut clip = Clip::new("片段", MediaKind::Video, 0, duration, Some(asset.id), false);
        clip.source_in_ms = 0;
        timeline.tracks[1].clips.push(clip);

        let settings = ExportSettings {
            width: 1920,
            height: 1080,
            fps: 30.0,
            bitrate_kbps: 16_000,
            prefer_hardware: true,
        };
        let plan = crate::engine::render_plan::build(
            &ProjectSettings::default(),
            &media,
            &timeline,
        )
        .expect("渲染计划");

        let dir = std::env::temp_dir().join(format!("frametale-cancel-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("取消.mp4");
        let part = partial_path(&output);

        let job = start(
            ffmpeg,
            Some(probe),
            ExportRequest {
                plan,
                settings,
                output: output.clone(),
                allow_overwrite: true,
                probes: Vec::new(),
            },
        )
        .expect("导出任务应能启动");

        // 等编码真正开始（收到 Started 事件）后再取消，确保测的是运行中取消。
        let mut saw_started = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut cancelled = false;
        while std::time::Instant::now() < deadline {
            while let Some(event) = job.try_recv() {
                match event {
                    ExportEvent::Started { .. } => {
                        saw_started = true;
                        job.cancel();
                    }
                    ExportEvent::Cancelled => {
                        cancelled = true;
                    }
                    ExportEvent::Failed { error, .. } => panic!("取消过程中不应失败：{error}"),
                    _ => {}
                }
            }
            if cancelled {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        assert!(saw_started, "应当先真正开始编码再取消");
        assert!(cancelled, "取消后必须收到 Cancelled 事件");
        assert!(!output.exists(), "取消后不应留下目标文件");
        assert!(!part.exists(), "取消后必须清理临时文件");

        drop(job);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 端到端验收：`FRAMETALE_EXPORT_FIXTURE=<目录>` 时用目录中的真实视频
    /// 组装多片段 / 多轨时间线，真实导出并校验。
    ///
    /// 可选 `FRAMETALE_EXPORT_OUT=<文件>` 指定输出位置（会保留文件）。
    #[test]
    fn export_fixture_end_to_end() {
        let Ok(dir) = std::env::var("FRAMETALE_EXPORT_FIXTURE") else {
            return;
        };
        let Some(probe) = Ffprobe::detect() else {
            eprintln!("未检测到 ffprobe，跳过导出验收");
            return;
        };
        let Some(ffmpeg) = Ffmpeg::detect() else {
            eprintln!("未检测到 ffmpeg，跳过导出验收");
            return;
        };

        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("读取素材目录")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .map(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "mp4" | "mov" | "mkv" | "webm" | "avi"
                            )
                        })
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        if paths.len() < 3 {
            eprintln!("素材目录中不足 3 个视频，跳过导出验收");
            return;
        }

        let mut media = MediaLibrary::new();
        let mut ids = Vec::new();
        for path in paths.iter().take(3) {
            let data = probe.probe(path).expect("ffprobe 应能读取素材");
            let asset = MediaAsset {
                id: Uuid::new_v4(),
                name: crate::utils::format::file_name(path),
                path: path.clone(),
                kind: MediaKind::Video,
                duration_ms: data.duration_ms,
                width: data.width,
                height: data.height,
                fps: data.fps,
                video_codec: data.video_codec,
                audio_codec: data.audio_codec,
                sample_rate: data.sample_rate,
                channels: data.channels,
                file_size: std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0),
                source_modified_ms: 0,
                imported_at_ms: 0,
                missing: false,
                thumbnail: None,
                note: None,
            };
            ids.push(asset.id);
            media.add_all([asset]);
        }

        let durations: Vec<i64> = media
            .assets
            .iter()
            .map(|asset| asset.duration_ms.unwrap_or(0))
            .collect();

        let mut timeline = Timeline::new_default();
        let clip_duration = |index: usize| durations[index].clamp(1_500, 3_000);
        let first = clip_duration(0);
        let second = clip_duration(1);
        let third = clip_duration(2);

        // 主视频轨道：三段首尾相接（第三段留 500ms 黑场）
        let mut clip_a = Clip::new("片段A", MediaKind::Video, 0, first, Some(ids[0]), false);
        clip_a.source_in_ms = durations[0].min(500);
        timeline.tracks[1].clips.push(clip_a);

        let mut clip_b = Clip::new(
            "片段B",
            MediaKind::Video,
            first,
            second,
            Some(ids[1]),
            false,
        );
        clip_b.source_in_ms = durations[1].min(1_000);
        timeline.tracks[1].clips.push(clip_b);

        let start_c = first + second + 500;
        let mut clip_c = Clip::new(
            "片段C",
            MediaKind::Video,
            start_c,
            third,
            Some(ids[2]),
            false,
        );
        clip_c.source_in_ms = 0;
        timeline.tracks[1].clips.push(clip_c);

        // 叠加轨道：第三段素材画中画
        let mut overlay = Clip::new(
            "叠加",
            MediaKind::Video,
            1_000,
            third.min(2_000),
            Some(ids[2]),
            false,
        );
        overlay.source_in_ms = durations[2].min(500);
        overlay.volume = 0.4;
        timeline.tracks[0].clips.push(overlay);

        // 音频轨道：从第一段素材分离出的音频
        let mut audio = Clip::new("分离音频", MediaKind::Audio, 0, first, Some(ids[0]), false);
        audio.volume = 0.35;
        timeline.tracks[2].clips.push(audio);

        let expected_duration = start_c + third;
        assert!(timeline.content_duration_ms() == expected_duration);

        // 可选：保存一份真实项目，供 GUI 打开做端到端验证。
        if let Some(path) = std::env::var_os("FRAMETALE_EXPORT_PROJECT_OUT") {
            let path = PathBuf::from(path);
            let project = crate::project::model::Project::new("导出验收");
            crate::project::persistence::save_document(&path, &project, &media, &timeline)
                .expect("保存验收项目");
            eprintln!("验收项目已保存：{}", path.display());
        }

        let output = std::env::var_os("FRAMETALE_EXPORT_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("frametale-export-{}.mp4", Uuid::new_v4()))
            });
        let _ = std::fs::remove_file(&output);

        let export_settings = ExportSettings {
            width: 1920,
            height: 1080,
            fps: 30.0,
            bitrate_kbps: 12_000,
            prefer_hardware: true,
        };

        let report = run_blocking(
            &ffmpeg,
            Some(&probe),
            &ProjectSettings::default(),
            &media,
            &timeline,
            &export_settings,
            output.clone(),
            true,
        )
        .expect("导出应成功");

        eprintln!(
            "导出完成：{} · {} · {} ms · {} 字节 · 回退={:?}",
            output.display(),
            report.encoder.label(),
            report.elapsed_ms,
            report.file_size,
            report.fallback_reason
        );
        for item in &report.verify.items {
            eprintln!(
                "  [{}] {}：{}",
                if item.ok { "通过" } else { "未通过" },
                item.label,
                item.detail
            );
        }

        assert!(output.is_file(), "输出文件应存在");
        assert!(report.file_size > 0, "输出文件不应为空");
        assert!(report.verify.verified, "应使用 ffprobe 完成校验");
        assert!(
            report.verify.ok(),
            "校验未通过：{:?}",
            report
                .verify
                .items
                .iter()
                .filter(|item| !item.ok)
                .map(|item| format!("{}：{}", item.label, item.detail))
                .collect::<Vec<_>>()
        );

        if std::env::var_os("FRAMETALE_EXPORT_OUT").is_none() {
            let _ = std::fs::remove_file(&output);
        }
    }
}
