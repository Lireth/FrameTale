//! 全局应用状态。
//!
//! 工作台的唯一数据源：项目、媒体库、时间线、选择、播放与历史。
//! 所有面板只读取这里的数据，通过命令层修改。

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::RenderImage;
use uuid::Uuid;

use crate::core::history::{History, Snapshot};
use crate::engine::decoder::{self, DecoderService, FrameKey};
use crate::engine::export::hardware::EncoderProbe;
use crate::engine::export::job::ExportJob;
use crate::engine::export::{ExportProgress, ExportReport, ExportSettings};
use crate::engine::probe::Ffprobe;
use crate::engine::probe_cache::ProbeCache;
use crate::engine::render_plan;
use crate::engine::thumbnail::Ffmpeg;
use crate::media::model::{MediaKind, MediaLibrary};
use crate::project::model::Project;
use crate::project::recent::RecentProjects;
use crate::timeline::model::{Clip, ClipboardClip, Timeline, Track};
use crate::utils::clock::now_ms;

/// 时间线片段的稳定引用（轨道 id + 片段 id）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClipRef {
    pub track_id: Uuid,
    pub clip_id: Uuid,
}

impl ClipRef {
    /// 构造引用。
    pub fn new(track_id: Uuid, clip_id: Uuid) -> Self {
        Self { track_id, clip_id }
    }
}

/// 当前选中对象。
///
/// 时间线片段支持多选，因此使用 `Clips` 列表；单选只是长度为 1 的特例。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    None,
    Asset(Uuid),
    Track(Uuid),
    Clips(Vec<ClipRef>),
}

impl Selection {
    /// 选中的片段引用。
    pub fn clip_refs(&self) -> &[ClipRef] {
        match self {
            Selection::Clips(refs) => refs,
            _ => &[],
        }
    }

    /// 片段是否被选中。
    pub fn contains_clip(&self, track_id: Uuid, clip_id: Uuid) -> bool {
        self.clip_refs()
            .iter()
            .any(|clip| clip.track_id == track_id && clip.clip_id == clip_id)
    }

    /// 是否选中了片段。
    pub fn has_clips(&self) -> bool {
        !self.clip_refs().is_empty()
    }
}

/// 面板可见性。
#[derive(Clone, Copy, Debug)]
pub struct PanelVisibility {
    pub media: bool,
    pub inspector: bool,
    pub timeline: bool,
    pub status_bar: bool,
}

impl Default for PanelVisibility {
    fn default() -> Self {
        Self {
            media: true,
            inspector: true,
            timeline: true,
            status_bar: true,
        }
    }
}

/// 预览区当前显示的一帧真实画面。
pub struct PreviewFrame {
    pub asset_id: Uuid,
    pub asset_name: String,
    /// 已解码的 BGRA 图像（可直接交给 GPUI 绘制）。
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    /// 该帧在源素材中的时间。
    pub source_ms: i64,
    /// 绝对帧序号（项目帧率下的帧网格）。
    pub frame_index: i64,
    /// 解码耗时（毫秒）。
    pub decode_ms: u64,
    /// 是否来自帧缓存。
    pub from_cache: bool,
}

/// 预览播放状态（UI 侧）。
#[derive(Default)]
pub struct PreviewState {
    /// 当前显示的帧。
    pub frame: Option<PreviewFrame>,
    /// 预览相关的提示 / 错误（没有画面时的原因）。
    pub message: Option<String>,
    /// 已提示过的解码错误序号（避免重复弹提示）。
    pub last_error_seq: u64,
    /// 最近一次请求的序号。
    pub request_id: u64,
    /// 是否仍在等待某一帧解码完成。
    pub pending: bool,
    /// 最近一次发请求的时间，用于超时保护。
    pub requested_at: Option<Instant>,
}

/// 播放头处应当显示的预览目标。
#[derive(Clone, Debug)]
pub struct PreviewTarget {
    pub asset_id: Uuid,
    pub asset_path: PathBuf,
    pub asset_name: String,
    pub is_image: bool,
    /// 源素材内的时间。
    pub source_ms: i64,
    /// 输出帧率（千分之一单位）。
    pub fps_milli: u32,
    pub codec: Option<String>,
    pub src_width: u32,
    pub src_height: u32,
    /// 期望显示的目标帧序号。
    pub frame_index: i64,
    /// 对应的缓存键。
    pub cache_key: FrameKey,
}

/// 导出面板需要的时间线摘要（在后台构建，避免每帧重算渲染计划）。
#[derive(Clone, Debug)]
pub struct ExportSummary {
    /// 生成摘要时的编辑序号：编辑后摘要自动失效。
    pub edit_seq: u64,
    /// 画面层描述（底 → 顶）。
    pub layers: String,
    /// 参与混音的音频段数。
    pub audio_segments: usize,
    /// 总时长（毫秒）。
    pub duration_ms: i64,
    /// 无法导出时的真实原因。
    pub error: Option<String>,
}

/// 导出工作面状态（运行期，不写入项目文件）。
pub struct ExportState {
    pub settings: ExportSettings,
    /// 输出路径；未选择时为 `None`。
    pub output: Option<PathBuf>,
    /// 是否已确认覆盖同名文件。
    pub overwrite_armed: bool,
    /// 编码器检测结果。
    pub probes: Option<Vec<EncoderProbe>>,
    pub probing: bool,
    /// 最近一次进度快照。
    pub progress: ExportProgress,
    /// 正在运行的任务。
    pub job: Option<ExportJob>,
    /// 最近一次成功导出的结果（含校验报告）。
    pub report: Option<ExportReport>,
    /// 最近一次失败原因。
    pub error: Option<String>,
    /// 时间线摘要缓存（后台计算，按 `edit_seq` 失效）。
    pub summary: Option<ExportSummary>,
    /// 是否正在后台分析时间线。
    pub summary_pending: bool,
}

impl Default for ExportState {
    fn default() -> Self {
        Self {
            settings: ExportSettings::for_project(
                &crate::project::model::ProjectSettings::default(),
            ),
            output: None,
            overwrite_armed: false,
            probes: None,
            probing: false,
            progress: ExportProgress::default(),
            job: None,
            report: None,
            error: None,
            summary: None,
            summary_pending: false,
        }
    }
}

impl ExportState {
    /// 是否有任务正在运行。
    pub fn is_running(&self) -> bool {
        self.job.is_some()
    }

    /// 是否已经结束（成功 / 失败 / 取消）。
    pub fn is_finished(&self) -> bool {
        self.progress.stage.is_terminal()
    }
}

/// 全局应用状态。
pub struct AppState {
    pub project: Project,
    pub media: MediaLibrary,
    pub timeline: Timeline,
    pub selection: Selection,
    pub playing: bool,
    pub dirty: bool,
    pub history: History,
    pub panes: PanelVisibility,
    pub ffprobe: Option<Ffprobe>,
    /// FFmpeg（用于生成缩略图），未检测到时为 `None`。
    pub ffmpeg: Option<Ffmpeg>,
    pub started_at: Instant,
    pub last_saved_at_ms: Option<u64>,
    /// 最近打开的项目（跨会话持久化）。
    pub recent: RecentProjects,
    /// FFprobe 结果缓存，后台导入线程与 UI 共享。
    pub probe_cache: Arc<Mutex<ProbeCache>>,
    /// 正在生成的缩略图数量（0 表示空闲）。
    pub thumbnail_pending: usize,
    /// 片段剪贴板（复制 / 粘贴使用，运行期状态）。
    pub clipboard: Vec<ClipboardClip>,
    /// 播放循环令牌，用于保证同一时刻只有一条播放任务。
    pub play_token: u64,
    /// 视频预览解码服务（独立工作线程 + ffmpeg 子进程）。
    pub decoder: DecoderService,
    /// 预览播放状态。
    pub preview: PreviewState,
    /// 导出工作面（设置、进度、任务句柄）。
    pub export: ExportState,
    /// 编辑序号：每次 `mark_dirty` 自增。
    ///
    /// 异步保存用它判断「保存期间用户是否又改了东西」，避免把已过期的
    /// 保存结果当成当前状态的已保存。
    pub edit_seq: u64,
    /// 是否有保存任务在执行（界面上显示「保存中…」）。
    pub saving: bool,
    /// 是否正在后台读取项目（界面上显示「打开中…」）。
    pub opening: bool,
    /// 正在导入的文件数（0 表示空闲）。
    pub importing: usize,
    /// 本次导入的文件总数（用于显示进度文案）。
    pub import_total: usize,
    /// 最近一次自动保存完成时间（Unix 毫秒）。
    pub autosaved_at_ms: Option<u64>,
    /// 最近一次自动保存失败原因。
    pub autosave_error: Option<String>,
    /// 是否有自动保存正在写盘。
    pub autosave_inflight: bool,
    /// 启动时发现的、可恢复的自动保存（按时间倒序）。
    pub recovery: Vec<crate::services::autosave::AutosaveEntry>,
    /// 上次运行是否异常退出。
    pub crashed_last_run: bool,
}

impl AppState {
    /// 创建初始状态。
    pub fn new(project: Project, ffprobe: Option<Ffprobe>, ffmpeg: Option<Ffmpeg>) -> Self {
        let decoder = DecoderService::new(ffmpeg.clone());
        Self {
            project,
            media: MediaLibrary::new(),
            timeline: Timeline::new_default(),
            selection: Selection::None,
            playing: false,
            dirty: false,
            history: History::new(64),
            panes: PanelVisibility::default(),
            ffprobe,
            ffmpeg,
            started_at: Instant::now(),
            last_saved_at_ms: None,
            recent: RecentProjects::load(),
            probe_cache: Arc::new(Mutex::new(ProbeCache::load())),
            thumbnail_pending: 0,
            clipboard: Vec::new(),
            play_token: 0,
            decoder,
            preview: PreviewState::default(),
            export: ExportState::default(),
            edit_seq: 0,
            saving: false,
            opening: false,
            importing: 0,
            import_total: 0,
            autosaved_at_ms: None,
            autosave_error: None,
            autosave_inflight: false,
            recovery: Vec::new(),
            crashed_last_run: false,
        }
    }

    /// 生成快照。
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            media: self.media.clone(),
            timeline: self.timeline.clone(),
        }
    }

    /// 在修改前记录快照。
    pub fn begin_change(&mut self) {
        let snapshot = self.snapshot();
        self.history.record(snapshot);
    }

    /// 丢弃刚记录、但并未真正生效的快照。
    pub fn discard_last_change(&mut self) {
        self.history.discard_last();
    }

    /// 标记项目已修改。
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.edit_seq = self.edit_seq.wrapping_add(1);
        self.project.modified_at_ms = now_ms();
    }

    /// 恢复快照。
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.project = snapshot.project;
        self.media = snapshot.media;
        self.timeline = snapshot.timeline;
        self.selection = Selection::None;
        self.dirty = true;
    }

    /// 撤销一步。
    pub fn undo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.undo(current) {
            Some(snapshot) => {
                self.restore(snapshot);
                true
            }
            None => false,
        }
    }

    /// 重做一步。
    pub fn redo(&mut self) -> bool {
        let current = self.snapshot();
        match self.history.redo(current) {
            Some(snapshot) => {
                self.restore(snapshot);
                true
            }
            None => false,
        }
    }

    /// 播放时长：时间线内容时长。
    pub fn playback_duration_ms(&self) -> i64 {
        self.timeline.content_duration_ms()
    }

    /// 播放头所在位置最上层的画面片段（用于预览信息展示）。
    ///
    /// 与导出共用 `render_plan` 的层级规则：轨道数组越靠前越在上层，
    /// 隐藏轨道不参与画面。因此预览取到的片段就是导出时最上层的那一段。
    pub fn clip_at_playhead(&self) -> Option<(&Track, &Clip)> {
        render_plan::top_visual_clip(&self.timeline, &self.media, self.timeline.playhead_ms)
    }

    /// 计算播放头处应当显示的预览目标。
    ///
    /// 返回 `Err` 时携带的是「这里为什么没有画面」的真实原因，
    /// 由预览区直接展示，绝不伪造画面。
    pub fn preview_target(&self) -> Result<PreviewTarget, String> {
        let Some((_track, clip)) = self.clip_at_playhead() else {
            return Err(if self.playback_duration_ms() == 0 {
                "时间线为空 · 导入素材并拖入时间线".to_string()
            } else {
                "播放头处没有画面".to_string()
            });
        };

        let Some(asset_id) = clip.asset_id else {
            return Err(format!("「{}」没有关联素材", clip.name));
        };
        let Some(asset) = self.media.find(asset_id) else {
            return Err(format!("「{}」引用的素材已不在媒体库中", clip.name));
        };
        if asset.kind == MediaKind::Audio {
            return Err("音频片段不产生画面".to_string());
        }
        if asset.path.as_os_str().is_empty() {
            return Err(format!("「{}」是示例占位素材，没有本地文件", asset.name));
        }
        if asset.missing || !asset.file_exists() {
            return Err(format!("素材源文件缺失：{}", asset.name));
        }

        let fps_milli = decoder::fps_milli(self.project.settings.fps);
        let is_image = asset.kind == MediaKind::Image;
        let mut source_ms = if is_image {
            0
        } else {
            render_plan::source_time_at(clip, self.timeline.playhead_ms)
        };
        // 片段尾部正好贴在素材结尾时，播放头可能落在「最后一个帧之后」，
        // 这里夹到素材末尾前 1ms，保证请求的帧真实存在（否则 ffmpeg 会输出 0 帧）。
        if !is_image {
            if let Some(duration) = asset.duration_ms.filter(|duration| *duration > 0) {
                source_ms = source_ms.min(duration.saturating_sub(1).max(0));
            }
        }
        let (src_width, src_height) = match (asset.width, asset.height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => (width, height),
            _ => (self.project.settings.width, self.project.settings.height),
        };
        let frame_index = if is_image {
            0
        } else {
            decoder::frame_index_at(source_ms, fps_milli)
        };

        Ok(PreviewTarget {
            asset_id,
            asset_path: asset.path.clone(),
            asset_name: asset.name.clone(),
            is_image,
            source_ms,
            fps_milli,
            codec: asset.video_codec.clone(),
            src_width,
            src_height,
            frame_index,
            cache_key: FrameKey::new(asset.path.clone(), fps_milli, frame_index),
        })
    }

    /// 项目名 + 未保存标记。
    pub fn project_title(&self) -> String {
        if self.dirty {
            format!("{} •", self.project.name)
        } else {
            self.project.name.clone()
        }
    }

    /// 运行时长（秒）。
    pub fn uptime_seconds(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }
}
