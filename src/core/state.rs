//! 全局应用状态。
//!
//! 工作台的唯一数据源：项目、媒体库、时间线、选择、播放与历史。
//! 所有面板只读取这里的数据，通过命令层修改。

use std::sync::{Arc, Mutex};
use std::time::Instant;

use uuid::Uuid;

use crate::core::history::{History, Snapshot};
use crate::engine::probe::Ffprobe;
use crate::engine::probe_cache::ProbeCache;
use crate::engine::thumbnail::Ffmpeg;
use crate::media::model::MediaLibrary;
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
}

impl AppState {
    /// 创建初始状态。
    pub fn new(project: Project, ffprobe: Option<Ffprobe>, ffmpeg: Option<Ffmpeg>) -> Self {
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

    /// 播放头所在位置的片段（用于预览信息展示）。
    ///
    /// 优先返回主视频轨道上的片段，其次才是叠加层，符合预览画面的直觉。
    pub fn clip_at_playhead(&self) -> Option<(&Track, &Clip)> {
        let playhead = self.timeline.playhead_ms;
        let by_kind = |kind: crate::timeline::model::TrackKind| {
            self.timeline.tracks.iter().find_map(|track| {
                if track.kind != kind {
                    return None;
                }
                track
                    .clips
                    .iter()
                    .find(|clip| clip.start_ms <= playhead && clip.end_ms() > playhead)
                    .map(|clip| (track, clip))
            })
        };

        by_kind(crate::timeline::model::TrackKind::Video)
            .or_else(|| by_kind(crate::timeline::model::TrackKind::Overlay))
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
