//! 预览运行时：持有解码工作线程、有界帧缓存与音频引擎。
//!
//! 由 UI 层持有（不进入 `AppState`），负责把时间线上的时间点映射为画面请求与音频输出。

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::engine::audio::AudioEngine;
use crate::engine::decoder::{CACHE_CAPACITY_FRAMES, CACHE_MAX_BYTES, DecodeWorker, WorkerConfig};
use crate::engine::frame_cache::{FrameCache, FrameData, FrameKey};
use crate::engine::resolve::{frame_index_at, preview_dimensions, resolve_audio, resolve_visual};
use crate::media::library::MediaKind;
use crate::project::model::Project;

struct ActiveVisual {
    asset_id: Uuid,
    worker: DecodeWorker,
}

struct ActiveAudio {
    clip_id: Uuid,
    engine: AudioEngine,
}

/// 预览运行时。
pub struct PreviewRuntime {
    cache: Arc<Mutex<FrameCache>>,
    dirty: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
    target_size: Option<(u32, u32)>,
    active_visual: Option<ActiveVisual>,
    desired_key: Option<FrameKey>,
    displayed: Option<(FrameKey, Arc<FrameData>)>,
    visual_absent: bool,
    muted: bool,
    audio: Option<ActiveAudio>,
    audio_clip_attempted: Option<Uuid>,
}

impl PreviewRuntime {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(FrameCache::new(
                CACHE_CAPACITY_FRAMES,
                CACHE_MAX_BYTES,
            ))),
            dirty: Arc::new(AtomicBool::new(false)),
            last_error: Arc::new(Mutex::new(None)),
            target_size: None,
            active_visual: None,
            desired_key: None,
            displayed: None,
            visual_absent: false,
            muted: false,
            audio: None,
            audio_clip_attempted: None,
        }
    }

    /// 按当前项目、播放头时间与播放状态同步画面请求与音频输出。
    ///
    /// 返回 `true` 表示画面或音频状态发生变化（界面可据此重绘）。
    pub fn sync(
        &mut self,
        project: &Project,
        timeline_time: f64,
        playing: bool,
        ffmpeg_bin: &str,
    ) -> bool {
        let dims = preview_dimensions(project.settings.width, project.settings.height);
        if self.target_size != Some(dims) {
            self.release_decoders();
            self.target_size = Some(dims);
        }
        let duration = project.duration_secs();
        // 播放到时间线末尾时停在最后一帧（而非空白）。
        let visual_time = if duration > 0.0 && timeline_time >= duration {
            (duration - 1e-6).max(0.0)
        } else {
            timeline_time
        };
        let visual_changed = self.sync_visual(project, visual_time, dims, ffmpeg_bin);
        let audio_changed = self.sync_audio(project, timeline_time, playing, ffmpeg_bin);
        visual_changed || audio_changed
    }

    fn sync_visual(
        &mut self,
        project: &Project,
        time: f64,
        dims: (u32, u32),
        ffmpeg_bin: &str,
    ) -> bool {
        let Some(selection) = resolve_visual(project, time) else {
            let changed = !self.visual_absent || self.displayed.is_some();
            self.visual_absent = true;
            self.desired_key = None;
            self.displayed = None;
            // 当前时间点没有可见画面，释放解码进程。
            self.active_visual = None;
            return changed;
        };
        let mut changed = self.visual_absent;
        self.visual_absent = false;

        let frame_index = match selection.kind {
            MediaKind::Image => 0,
            _ => frame_index_at(selection.source_time_secs, selection.source_fps),
        };
        let key = FrameKey {
            asset_id: selection.asset_id,
            frame_index,
        };

        let asset_changed =
            self.active_visual.as_ref().map(|active| active.asset_id) != Some(selection.asset_id);
        if asset_changed {
            self.active_visual = None;
            if let Ok(mut error) = self.last_error.lock() {
                *error = None;
            }
            // 切换素材时立即清掉旧素材画面，避免新素材解码中/失败时残留旧帧。
            self.displayed = None;
            changed = true;
            let worker = DecodeWorker::spawn(
                WorkerConfig {
                    ffmpeg_bin: ffmpeg_bin.to_string(),
                    asset_id: selection.asset_id,
                    path: selection.asset_path.clone(),
                    width: dims.0,
                    height: dims.1,
                    fps: selection.source_fps,
                    is_image: selection.kind == MediaKind::Image,
                },
                self.cache.clone(),
                self.last_error.clone(),
                self.dirty.clone(),
            );
            self.active_visual = Some(ActiveVisual {
                asset_id: selection.asset_id,
                worker,
            });
            self.desired_key = None;
        }

        // 先查缓存：命中时直接显示，不向解码 worker 发起请求。
        let hit = self.cache.lock().ok().and_then(|mut cache| cache.get(&key));
        if let Some(data) = hit {
            let already_displayed = self
                .displayed
                .as_ref()
                .map(|(displayed_key, _)| *displayed_key)
                == Some(key);
            if !already_displayed {
                self.displayed = Some((key, data));
                changed = true;
            }
            self.desired_key = Some(key);
            return changed;
        }

        // 缓存未命中：仅在目标帧变化时请求解码。
        if self.desired_key != Some(key) {
            if let Some(active) = &self.active_visual {
                active.worker.request(frame_index);
            }
            self.desired_key = Some(key);
        }
        changed
    }

    fn sync_audio(
        &mut self,
        project: &Project,
        time: f64,
        playing: bool,
        ffmpeg_bin: &str,
    ) -> bool {
        if !playing {
            let had_audio = self.audio.is_some();
            self.audio = None;
            self.audio_clip_attempted = None;
            return had_audio;
        }

        let mut changed = false;
        if let Some(active) = &self.audio {
            let clip_id = active.clip_id;
            if active.engine.is_failed()
                || active.engine.is_stalled()
                || active.engine.is_finished()
            {
                self.audio = None;
                self.audio_clip_attempted = Some(clip_id);
                changed = true;
            }
        }

        let Some(selection) = resolve_audio(project, time) else {
            if self.audio.is_some() {
                self.audio = None;
                changed = true;
            }
            self.audio_clip_attempted = None;
            return changed;
        };

        if let Some(active) = &self.audio {
            if active.clip_id == selection.clip_id {
                return changed;
            }
            self.audio = None;
            changed = true;
        }
        if self.audio_clip_attempted == Some(selection.clip_id) {
            return changed;
        }

        match AudioEngine::new(
            ffmpeg_bin,
            &selection.asset_path,
            selection.source_time_secs,
            time,
            self.muted,
        ) {
            Ok(engine) => {
                self.audio = Some(ActiveAudio {
                    clip_id: selection.clip_id,
                    engine,
                });
            }
            Err(err) => {
                tracing::warn!("音频播放不可用：{err}");
            }
        }
        self.audio_clip_attempted = Some(selection.clip_id);
        changed = true;
        changed
    }

    /// 音频主时钟（时间线时间）；无音频或音频结束时返回 `None`。
    pub fn audio_clock(&self) -> Option<f64> {
        self.audio
            .as_ref()
            .and_then(|active| active.engine.timeline_time())
    }

    pub fn displayed_key(&self) -> Option<FrameKey> {
        self.displayed.as_ref().map(|(key, _)| *key)
    }

    pub fn displayed_frame(&self) -> Option<Arc<FrameData>> {
        self.displayed.as_ref().map(|(_, frame)| frame.clone())
    }

    /// 界面是否应清掉旧画面：无可见片段、新素材尚未出帧/正在解码，或解码出错。
    pub fn frame_should_clear(&self) -> bool {
        if self.visual_absent {
            return true;
        }
        if self.last_error.lock().map(|e| e.is_some()).unwrap_or(false) {
            return true;
        }
        self.displayed.is_none() && self.desired_key.is_some()
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|error| error.clone())
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(active) = &self.audio {
            active.engine.set_muted(muted);
        }
    }

    /// 立即停止当前音频输出（暂停 / 拖动播放头时调用）。
    pub fn stop_audio(&mut self) {
        self.audio = None;
        self.audio_clip_attempted = None;
    }

    pub fn cached_frames(&self) -> usize {
        self.cache.lock().map(|cache| cache.len()).unwrap_or(0)
    }

    pub fn cached_bytes(&self) -> usize {
        self.cache
            .lock()
            .map(|cache| cache.used_bytes())
            .unwrap_or(0)
    }

    /// 释放解码进程、音频与帧缓存；界面层可保留最后一帧继续显示。
    pub fn release_decoders(&mut self) {
        self.audio = None;
        self.audio_clip_attempted = None;
        self.active_visual = None;
        self.desired_key = None;
        self.displayed = None;
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
        if let Ok(mut error) = self.last_error.lock() {
            *error = None;
        }
        self.visual_absent = false;
    }

    /// 切换项目时彻底释放预览资源。
    pub fn release_all(&mut self) {
        self.release_decoders();
        self.visual_absent = true;
    }
}

impl Default for PreviewRuntime {
    fn default() -> Self {
        Self::new()
    }
}
