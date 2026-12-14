//! 时间线编辑服务：片段增删改、裁剪、分割、剪贴板与轨道管理。
//!
//! 所有函数只修改 `AppState` 中的数据模型，不触碰 UI；
//! 历史快照由调用方在操作前通过 `AppState::begin_change()` 记录。

use uuid::Uuid;

use crate::core::state::{AppState, ClipRef, Selection};
use crate::media::model::MediaKind;
use crate::timeline::model::{Clip, ClipboardClip, Track, TrackKind, MIN_CLIP_MS};

/// 素材缺失时的默认片段时长（毫秒）。
const DEFAULT_CLIP_MS: i64 = 5_000;

/// 校验素材能否加入指定轨道（不修改状态）。
pub fn validate_add_asset(state: &AppState, asset_id: Uuid, track_id: Uuid) -> Result<(), String> {
    let asset = state
        .media
        .find(asset_id)
        .ok_or_else(|| "素材不存在，可能已被移除".to_string())?;
    if asset.missing {
        return Err("素材源文件缺失，无法加入时间线".to_string());
    }

    let track = state
        .timeline
        .track(track_id)
        .ok_or_else(|| "目标轨道不存在".to_string())?;
    if track.locked {
        return Err("目标轨道已锁定".to_string());
    }
    if !track.accepts(asset.kind) {
        return Err(format!(
            "{}素材不能放入{}",
            asset.kind.label(),
            track.kind.label()
        ));
    }
    Ok(())
}

/// 把素材加入指定轨道。
pub fn add_asset_clip(
    state: &mut AppState,
    asset_id: Uuid,
    track_id: Uuid,
    start_ms: i64,
) -> Result<ClipRef, String> {
    validate_add_asset(state, asset_id, track_id)?;

    let asset = state
        .media
        .find(asset_id)
        .cloned()
        .ok_or_else(|| "素材不存在，可能已被移除".to_string())?;

    let duration = asset
        .duration_ms
        .filter(|duration| *duration >= MIN_CLIP_MS)
        .unwrap_or(DEFAULT_CLIP_MS);

    let clip = Clip::new(
        asset.name.clone(),
        asset.kind,
        start_ms.max(0),
        duration,
        Some(asset.id),
        asset.missing,
    );
    let clip_id = clip.id;

    state
        .timeline
        .track_mut(track_id)
        .expect("轨道已确认存在")
        .insert_clip(clip);
    Ok(ClipRef::new(track_id, clip_id))
}

/// 把片段移动到目标轨道的指定时间（保持时长与源入点）。
pub fn move_clip(
    state: &mut AppState,
    clip_ref: ClipRef,
    target_track_id: Uuid,
    new_start_ms: i64,
) -> Result<ClipRef, String> {
    let clip = state
        .timeline
        .clip(clip_ref.track_id, clip_ref.clip_id)
        .cloned()
        .ok_or_else(|| "片段不存在".to_string())?;

    let source = state
        .timeline
        .track(clip_ref.track_id)
        .ok_or_else(|| "源轨道不存在".to_string())?;
    if source.locked {
        return Err("源轨道已锁定".to_string());
    }

    let target = state
        .timeline
        .track(target_track_id)
        .ok_or_else(|| "目标轨道不存在".to_string())?;
    if target.locked {
        return Err("目标轨道已锁定".to_string());
    }
    if !target.accepts(clip.kind) {
        return Err("目标轨道类型与片段不匹配".to_string());
    }

    let start = new_start_ms.max(0);
    if target_track_id == clip_ref.track_id {
        if let Some(stored) = state.timeline.clip_mut(clip_ref.track_id, clip_ref.clip_id) {
            stored.start_ms = start;
        }
        if let Some(track) = state.timeline.track_mut(clip_ref.track_id) {
            track.clips.sort_by_key(|clip| clip.start_ms);
        }
        return Ok(clip_ref);
    }

    state
        .timeline
        .remove_clip(clip_ref.track_id, clip_ref.clip_id);
    let mut moved = clip;
    moved.start_ms = start;
    state
        .timeline
        .track_mut(target_track_id)
        .expect("目标轨道已确认存在")
        .insert_clip(moved);

    Ok(ClipRef::new(target_track_id, clip_ref.clip_id))
}

/// 调整片段左边界（入点）：同时移动时间线起点与源素材入点。
pub fn trim_clip_start(
    state: &mut AppState,
    clip_ref: ClipRef,
    new_start_ms: i64,
) -> Result<(), String> {
    ensure_unlocked(state, clip_ref.track_id)?;
    let clip = state
        .timeline
        .clip(clip_ref.track_id, clip_ref.clip_id)
        .cloned()
        .ok_or_else(|| "片段不存在".to_string())?;

    let (start, duration, source_in) = clamp_trim_start(&clip, new_start_ms);
    if let Some(stored) = state.timeline.clip_mut(clip_ref.track_id, clip_ref.clip_id) {
        stored.start_ms = start;
        stored.duration_ms = duration;
        stored.source_in_ms = source_in;
    }
    if let Some(track) = state.timeline.track_mut(clip_ref.track_id) {
        track.clips.sort_by_key(|clip| clip.start_ms);
    }
    Ok(())
}

/// 调整片段右边界（出点）：只改变持续时间。
pub fn trim_clip_end(
    state: &mut AppState,
    clip_ref: ClipRef,
    new_end_ms: i64,
) -> Result<(), String> {
    ensure_unlocked(state, clip_ref.track_id)?;
    let clip = state
        .timeline
        .clip(clip_ref.track_id, clip_ref.clip_id)
        .cloned()
        .ok_or_else(|| "片段不存在".to_string())?;

    let source_total = clip
        .asset_id
        .and_then(|asset_id| state.media.find(asset_id))
        .and_then(|asset| asset.duration_ms);
    let duration = clamp_trim_end(&clip, new_end_ms, source_total);

    if let Some(stored) = state.timeline.clip_mut(clip_ref.track_id, clip_ref.clip_id) {
        stored.duration_ms = duration;
    }
    Ok(())
}

/// 在指定时间点分割片段，返回右半段的引用。
pub fn split_clip(state: &mut AppState, clip_ref: ClipRef, at_ms: i64) -> Result<ClipRef, String> {
    ensure_unlocked(state, clip_ref.track_id)?;
    let clip = state
        .timeline
        .clip(clip_ref.track_id, clip_ref.clip_id)
        .cloned()
        .ok_or_else(|| "片段不存在".to_string())?;

    if at_ms < clip.start_ms + MIN_CLIP_MS || at_ms > clip.end_ms() - MIN_CLIP_MS {
        return Err("分割点太靠近片段边缘".to_string());
    }

    let left_duration = at_ms - clip.start_ms;
    let right_duration = clip.end_ms() - at_ms;

    let right = Clip {
        id: Uuid::new_v4(),
        name: clip.name.clone(),
        kind: clip.kind,
        start_ms: at_ms,
        duration_ms: right_duration,
        source_in_ms: clip.source_in_ms + left_duration,
        asset_id: clip.asset_id,
        missing: clip.missing,
    };
    let right_ref = ClipRef::new(clip_ref.track_id, right.id);

    if let Some(stored) = state.timeline.clip_mut(clip_ref.track_id, clip_ref.clip_id) {
        stored.duration_ms = left_duration;
    }
    if let Some(track) = state.timeline.track_mut(clip_ref.track_id) {
        track.insert_clip(right);
    }

    Ok(right_ref)
}

/// 当前应参与分割的片段：优先选中片段，否则取播放头下所有未锁定轨道上的片段。
pub fn split_targets(state: &AppState) -> Vec<ClipRef> {
    let playhead = state.timeline.playhead_ms;
    let selected: Vec<ClipRef> = state
        .selection
        .clip_refs()
        .iter()
        .copied()
        .filter(|clip_ref| {
            state
                .timeline
                .clip(clip_ref.track_id, clip_ref.clip_id)
                .map(|clip| {
                    clip.contains_ms(playhead)
                        && state
                            .timeline
                            .track(clip_ref.track_id)
                            .map(|track| !track.locked)
                            .unwrap_or(false)
                })
                .unwrap_or(false)
        })
        .collect();

    if !selected.is_empty() {
        return selected;
    }

    state
        .timeline
        .tracks
        .iter()
        .filter(|track| !track.locked)
        .flat_map(|track| {
            track
                .clips
                .iter()
                .filter(|clip| clip.contains_ms(playhead))
                .map(|clip| ClipRef::new(track.id, clip.id))
        })
        .collect()
}

/// 在播放头处分割全部目标片段，返回分割数量。
pub fn split_at_playhead(state: &mut AppState) -> usize {
    let targets = split_targets(state);
    let playhead = state.timeline.playhead_ms;
    targets
        .into_iter()
        .filter(|clip_ref| split_clip(state, *clip_ref, playhead).is_ok())
        .count()
}

/// 删除若干片段，返回删除数量。
pub fn delete_clips(state: &mut AppState, refs: &[ClipRef]) -> usize {
    let mut removed = 0;
    for clip_ref in refs {
        if state
            .timeline
            .remove_clip(clip_ref.track_id, clip_ref.clip_id)
            .is_some()
        {
            removed += 1;
        }
    }
    removed
}

/// 复制当前选中片段到剪贴板。
pub fn copy_selection(state: &mut AppState) -> usize {
    let refs = state.selection.clip_refs().to_vec();
    state.clipboard.clear();
    for clip_ref in refs {
        if let Some(clip) = state
            .timeline
            .clip(clip_ref.track_id, clip_ref.clip_id)
            .cloned()
        {
            state.clipboard.push(ClipboardClip {
                track_id: clip_ref.track_id,
                clip,
            });
        }
    }
    state.clipboard.len()
}

/// 把剪贴板内容粘贴到指定时间，返回粘贴数量并选中新片段。
pub fn paste(state: &mut AppState, at_ms: i64) -> Result<usize, String> {
    if state.clipboard.is_empty() {
        return Err("剪贴板为空".to_string());
    }

    let base = state
        .clipboard
        .iter()
        .map(|item| item.clip.start_ms)
        .min()
        .unwrap_or(0);
    let offset = at_ms.max(0) - base;

    // 先确定全部目标轨道，避免中途失败留下半次粘贴
    let mut plan: Vec<(Uuid, Clip)> = Vec::new();
    for item in state.clipboard.clone() {
        let mut clip = item.clip;
        clip.id = Uuid::new_v4();
        clip.start_ms = (clip.start_ms + offset).max(0);
        let track_id = resolve_track(state, item.track_id, clip.kind)?;
        plan.push((track_id, clip));
    }

    let mut pasted = Vec::new();
    for (track_id, clip) in plan {
        let clip_id = clip.id;
        state
            .timeline
            .track_mut(track_id)
            .expect("轨道已确认存在")
            .insert_clip(clip);
        pasted.push(ClipRef::new(track_id, clip_id));
    }

    let count = pasted.len();
    state.selection = Selection::Clips(pasted);
    Ok(count)
}

/// 复制一份当前选中片段到紧邻其后，返回新片段数量。
pub fn duplicate_selection(state: &mut AppState) -> Result<usize, String> {
    let refs = state.selection.clip_refs().to_vec();
    if refs.is_empty() {
        return Err("还没有选中片段".to_string());
    }

    let mut created = Vec::new();
    for clip_ref in refs {
        let Some(source_track) = state.timeline.track(clip_ref.track_id) else {
            continue;
        };
        if source_track.locked {
            continue;
        }
        let Some(clip) = source_track.clip(clip_ref.clip_id).cloned() else {
            continue;
        };

        let mut copy = clip.clone();
        copy.id = Uuid::new_v4();
        copy.start_ms = clip.end_ms();
        let id = copy.id;
        state
            .timeline
            .track_mut(clip_ref.track_id)
            .expect("轨道已确认存在")
            .insert_clip(copy);
        created.push(ClipRef::new(clip_ref.track_id, id));
    }

    if created.is_empty() {
        return Err("没有可复制的片段".to_string());
    }
    state.selection = Selection::Clips(created.clone());
    Ok(created.len())
}

/// 新增轨道，返回轨道 id。
pub fn add_track(state: &mut AppState, kind: TrackKind) -> Uuid {
    let index = if kind == TrackKind::Audio {
        state.timeline.tracks.len()
    } else {
        state
            .timeline
            .tracks
            .iter()
            .position(|track| track.kind == TrackKind::Audio)
            .unwrap_or(state.timeline.tracks.len())
    };

    let number = if kind == TrackKind::Audio {
        state
            .timeline
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Audio)
            .count()
            + 1
    } else {
        state
            .timeline
            .tracks
            .iter()
            .filter(|track| track.is_video_like())
            .count()
            + 1
    };
    let prefix = if kind == TrackKind::Audio { "A" } else { "V" };
    let track = Track::new(kind, format!("{prefix}{number}"));
    let id = track.id;
    state.timeline.tracks.insert(index, track);
    id
}

/// 删除轨道（连同其片段）。
pub fn remove_track(state: &mut AppState, track_id: Uuid) -> Result<(), String> {
    if state.timeline.tracks.len() <= 1 {
        return Err("至少需要保留一条轨道".to_string());
    }
    let index = state
        .timeline
        .track_index(track_id)
        .ok_or_else(|| "轨道不存在".to_string())?;
    state.timeline.tracks.remove(index);
    state.selection = Selection::None;
    Ok(())
}

/// 计算左边界裁剪后的（起始时间, 持续时间, 源入点）。
fn clamp_trim_start(clip: &Clip, new_start_ms: i64) -> (i64, i64, i64) {
    let end = clip.end_ms();
    let max_start = end - MIN_CLIP_MS;

    let source_limit = if clip.kind == MediaKind::Image {
        0
    } else {
        clip.start_ms - clip.source_in_ms
    };
    let min_start = source_limit.max(0);

    let start = new_start_ms.clamp(min_start, max_start.max(min_start));
    let duration = end - start;
    let source_in = if clip.kind == MediaKind::Image {
        0
    } else {
        clip.source_in_ms + (start - clip.start_ms)
    };
    (start, duration, source_in)
}

/// 计算右边界裁剪后的持续时间。
fn clamp_trim_end(clip: &Clip, new_end_ms: i64, source_total_ms: Option<i64>) -> i64 {
    let min_end = clip.start_ms + MIN_CLIP_MS;
    let mut end = new_end_ms.max(min_end);

    if clip.kind != MediaKind::Image {
        if let Some(total) = source_total_ms {
            let available = (total - clip.source_in_ms).max(MIN_CLIP_MS);
            end = end.min(clip.start_ms + available);
        }
    }

    (end - clip.start_ms).max(MIN_CLIP_MS)
}

fn ensure_unlocked(state: &AppState, track_id: Uuid) -> Result<(), String> {
    let track = state
        .timeline
        .track(track_id)
        .ok_or_else(|| "轨道不存在".to_string())?;
    if track.locked {
        return Err("轨道已锁定".to_string());
    }
    Ok(())
}

fn resolve_track(state: &AppState, preferred: Uuid, kind: MediaKind) -> Result<Uuid, String> {
    if let Some(track) = state.timeline.track(preferred) {
        if !track.locked && track.accepts(kind) {
            return Ok(preferred);
        }
    }
    state
        .timeline
        .tracks
        .iter()
        .find(|track| !track.locked && track.accepts(kind))
        .map(|track| track.id)
        .ok_or_else(|| "没有可用的未锁定轨道".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::model::MediaAsset;
    use crate::project::model::Project;
    use crate::utils::clock::now_ms;

    fn state_with_asset(kind: MediaKind, duration_ms: Option<i64>) -> (AppState, Uuid) {
        let mut state = AppState::new(Project::new("时间线测试"), None, None);
        let asset_id = Uuid::new_v4();
        state.media.add_all([MediaAsset {
            id: asset_id,
            name: "测试素材".to_string(),
            path: std::env::temp_dir().join("frametale-timeline-test.mp4"),
            kind,
            duration_ms,
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: None,
            sample_rate: None,
            channels: None,
            file_size: 1024,
            source_modified_ms: 1,
            imported_at_ms: now_ms(),
            missing: false,
            thumbnail: None,
            note: None,
        }]);
        (state, asset_id)
    }

    fn video_track(state: &AppState) -> Uuid {
        state
            .timeline
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video)
            .map(|track| track.id)
            .expect("存在主视频轨道")
    }

    #[test]
    fn add_clip_uses_asset_duration_and_selects_position() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(8_000));
        let track = video_track(&state);

        let clip_ref = add_asset_clip(&mut state, asset_id, track, 1_000).expect("应能加入片段");
        let clip = state.timeline.clip(track, clip_ref.clip_id).unwrap();
        assert_eq!(clip.start_ms, 1_000);
        assert_eq!(clip.duration_ms, 8_000);
        assert_eq!(clip.source_in_ms, 0);
    }

    #[test]
    fn clip_cannot_enter_audio_track() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(2_000));
        let audio = state
            .timeline
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .map(|track| track.id)
            .unwrap();
        assert!(add_asset_clip(&mut state, asset_id, audio, 0).is_err());
    }

    #[test]
    fn trim_adjusts_source_in_and_respects_limits() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(10_000));
        let track = video_track(&state);
        let clip_ref = add_asset_clip(&mut state, asset_id, track, 2_000).unwrap();

        trim_clip_start(&mut state, clip_ref, 3_000).unwrap();
        let clip = state.timeline.clip(track, clip_ref.clip_id).unwrap();
        assert_eq!(clip.start_ms, 3_000);
        assert_eq!(clip.source_in_ms, 1_000);
        assert_eq!(clip.duration_ms, 9_000);
        assert_eq!(clip.source_out_ms(), 10_000);

        // 向右裁剪不能超过源素材总时长
        trim_clip_end(&mut state, clip_ref, 99_000).unwrap();
        let clip = state.timeline.clip(track, clip_ref.clip_id).unwrap();
        assert_eq!(clip.source_out_ms(), 10_000);

        // 向左裁剪不能早于源素材 0 点
        trim_clip_start(&mut state, clip_ref, 0).unwrap();
        let clip = state.timeline.clip(track, clip_ref.clip_id).unwrap();
        assert_eq!(clip.source_in_ms, 0);
        assert_eq!(clip.start_ms, 2_000);
    }

    #[test]
    fn split_produces_two_contiguous_parts() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(10_000));
        let track = video_track(&state);
        let clip_ref = add_asset_clip(&mut state, asset_id, track, 0).unwrap();

        let right = split_clip(&mut state, clip_ref, 4_000).expect("应能分割");
        let left_clip = state.timeline.clip(track, clip_ref.clip_id).unwrap();
        let right_clip = state.timeline.clip(track, right.clip_id).unwrap();

        assert_eq!(left_clip.duration_ms, 4_000);
        assert_eq!(left_clip.source_out_ms(), 4_000);
        assert_eq!(right_clip.source_in_ms, 4_000);
        assert_eq!(right_clip.duration_ms, 6_000);
        assert_eq!(right_clip.start_ms, 4_000);
    }

    #[test]
    fn delete_and_move_keep_model_consistent() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(3_000));
        let track = video_track(&state);
        let overlay = state.timeline.tracks[0].id;
        let clip_ref = add_asset_clip(&mut state, asset_id, track, 5_000).unwrap();

        move_clip(&mut state, clip_ref, overlay, 1_000).unwrap();
        assert!(state.timeline.clip(track, clip_ref.clip_id).is_none());
        let moved = state.timeline.clip(overlay, clip_ref.clip_id).unwrap();
        assert_eq!(moved.start_ms, 1_000);

        assert_eq!(
            delete_clips(&mut state, &[ClipRef::new(overlay, clip_ref.clip_id)]),
            1
        );
        assert!(state.timeline.clip(overlay, clip_ref.clip_id).is_none());
    }

    #[test]
    fn copy_paste_creates_new_clip_ids() {
        let (mut state, asset_id) = state_with_asset(MediaKind::Video, Some(2_000));
        let track = video_track(&state);
        let clip_ref = add_asset_clip(&mut state, asset_id, track, 0).unwrap();
        state.selection = Selection::Clips(vec![clip_ref]);

        assert_eq!(copy_selection(&mut state), 1);
        let pasted = paste(&mut state, 8_000).expect("应能粘贴");
        assert_eq!(pasted, 1);
        assert_eq!(state.timeline.track(track).unwrap().clips.len(), 2);
        let ids: Vec<_> = state
            .timeline
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|clip| clip.id)
            .collect();
        assert_ne!(ids[0], ids[1]);
        assert!(ids.contains(&clip_ref.clip_id));
    }

    #[test]
    fn track_add_and_remove() {
        let mut state = AppState::new(Project::new("轨道测试"), None, None);
        let video = add_track(&mut state, TrackKind::Video);
        let audio = add_track(&mut state, TrackKind::Audio);
        assert_eq!(state.timeline.tracks.len(), 5);

        // 新视频轨道插在音频之前
        let video_index = state.timeline.track_index(video).unwrap();
        let audio_index = state.timeline.track_index(audio).unwrap();
        assert!(video_index < audio_index);

        remove_track(&mut state, video).unwrap();
        assert_eq!(state.timeline.tracks.len(), 4);
    }
}
