//! 媒体导入服务：系统文件对话框、后台探测、缩略图任务与文件状态检查。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::engine::probe::{Ffprobe, ProbeData};
use crate::engine::probe_cache::ProbeCache;
use crate::engine::thumbnail::{self, Ffmpeg};
use crate::media::model::{MediaAsset, MediaKind};
use crate::utils::clock::now_ms;
use crate::utils::format::{extension, file_name};
use crate::utils::paths::{file_size, modified_ms, normalize_key};

/// 一次导入的结果。
#[derive(Clone, Debug, Default)]
pub struct ImportOutcome {
    /// 成功导入的素材。
    pub assets: Vec<MediaAsset>,
    /// 单个文件的失败原因。
    pub errors: Vec<String>,
    /// 因路径已存在而跳过的文件。
    pub duplicates: Vec<String>,
    /// 探测期间命中本地缓存的文件数。
    pub cache_hits: usize,
}

/// 打开系统文件选择框（阻塞调用，应放在后台线程执行）。
pub fn pick_media_files() -> Vec<PathBuf> {
    let picked = rfd::FileDialog::new()
        .set_title("导入素材")
        .add_filter(
            "媒体文件",
            &[
                "mp4", "mov", "mkv", "avi", "webm", "m4v", "mts", "mp3", "wav", "flac", "aac",
                "m4a", "ogg", "png", "jpg", "jpeg", "bmp", "webp", "gif",
            ],
        )
        .add_filter("所有文件", &["*"])
        .pick_files();

    picked.unwrap_or_default()
}

/// 在后台线程池中弹出文件选择框。
pub async fn pick_files_async() -> Vec<PathBuf> {
    crate::services::runtime()
        .spawn_blocking(pick_media_files)
        .await
        .unwrap_or_default()
}

/// 在后台线程池中执行导入（含 ffprobe 探测）。
///
/// 探测结果会写入 `ProbeCache` 并立即持久化，
/// 这样重新打开项目时同样的文件不会再启动 ffprobe。
pub async fn import_paths_async(
    paths: Vec<PathBuf>,
    ffprobe: Option<Ffprobe>,
    cache: Arc<Mutex<ProbeCache>>,
    existing: HashSet<String>,
) -> ImportOutcome {
    crate::services::runtime()
        .spawn_blocking(move || {
            let mut guard = cache.lock().unwrap_or_else(|poison| poison.into_inner());
            let outcome = import_paths(&paths, ffprobe.as_ref(), &mut guard, &existing);
            guard.persist();
            outcome
        })
        .await
        .unwrap_or_default()
}

/// 导入一批文件。
///
/// - 扩展名不支持、文件不存在、无法读取都会记为错误；
/// - 路径已存在于媒体库（或在本次批次中重复）会被跳过；
/// - 探测缓存命中时不启动 ffprobe；
/// - 未命中缓存的文件用「有限并发」调用 ffprobe（并发数 = min(4, CPU 核数)），
///   一批几十个文件时比串行快数倍，同时不会把机器压满。
pub fn import_paths(
    paths: &[PathBuf],
    ffprobe: Option<&Ffprobe>,
    cache: &mut ProbeCache,
    existing: &HashSet<String>,
) -> ImportOutcome {
    let mut outcome = ImportOutcome::default();
    let mut seen = existing.clone();

    // 第一步：去重 + 扩展名校验 + 缓存命中，得到「待探测」任务列表。
    let mut slots: Vec<Option<Result<MediaAsset, String>>> = Vec::with_capacity(paths.len());
    let mut jobs: Vec<(usize, PathBuf, u64, u64)> = Vec::new();

    for path in paths {
        let key = normalize_key(path);
        if seen.contains(&key) {
            outcome.duplicates.push(file_name(path));
            continue;
        }
        let mut asset = match base_asset(path) {
            Ok(asset) => asset,
            Err(error) => {
                slots.push(Some(Err(error)));
                continue;
            }
        };
        seen.insert(key);

        let size = asset.file_size;
        let modified = asset.source_modified_ms;
        if let Some(cached) = cache.get(path, size, modified) {
            outcome.cache_hits += 1;
            apply_probe(&mut asset, &cached);
            slots.push(Some(Ok(asset)));
        } else {
            jobs.push((slots.len(), path.clone(), size, modified));
            slots.push(Some(Ok(asset)));
        }
    }

    // 第二步：并发探测未命中缓存的文件。
    if !jobs.is_empty() {
        if let Some(probe) = ffprobe {
            let results = probe_paths(probe, &jobs);
            for (index, result) in results {
                let Some(Some(Ok(asset))) = slots.get_mut(index) else {
                    continue;
                };
                match result {
                    Ok(data) => {
                        cache.insert(&asset.path, asset.file_size, asset.source_modified_ms, data.clone());
                        apply_probe(asset, &data);
                    }
                    Err(error) => {
                        asset.note = Some(format!("元数据探测失败：{error}"));
                    }
                }
            }
        } else {
            for (index, _, _, _) in &jobs {
                if let Some(Some(Ok(asset))) = slots.get_mut(*index) {
                    asset.note = Some("未检测到 ffprobe，元数据待补充".to_string());
                }
            }
        }
    }

    // 第三步：按输入顺序输出结果。
    for slot in slots.into_iter().flatten() {
        match slot {
            Ok(mut asset) => {
                // 图片没有时长，补一个默认展示时长
                if asset.kind == MediaKind::Image && asset.duration_ms.is_none() {
                    asset.duration_ms = Some(5_000);
                }
                outcome.assets.push(asset);
            }
            Err(error) => outcome.errors.push(error),
        }
    }

    outcome
}

/// 探测并发数：上限 4，避免几十个 ffprobe 同时把磁盘打满。
fn probe_concurrency() -> usize {
    std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(2)
        .clamp(1, 4)
}

/// 用有限并发执行 ffprobe，返回与输入索引对应的探测结果。
fn probe_paths(
    probe: &Ffprobe,
    jobs: &[(usize, PathBuf, u64, u64)],
) -> Vec<(usize, Result<ProbeData, String>)> {
    let threads = probe_concurrency().min(jobs.len()).max(1);
    if threads == 1 {
        return jobs
            .iter()
            .map(|(index, path, _, _)| (*index, probe.probe(path)))
            .collect();
    }

    let chunk = (jobs.len() + threads - 1) / threads;
    let mut results: Vec<(usize, Result<ProbeData, String>)> = Vec::with_capacity(jobs.len());

    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(chunk.max(1))
            .map(|group| {
                scope.spawn(move || {
                    group
                        .iter()
                        .map(|(index, path, _, _)| (*index, probe.probe(path)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        for handle in handles {
            match handle.join() {
                Ok(chunk_results) => results.extend(chunk_results),
                Err(_) => {
                    // 子线程 panic 不应该让整批导入失败：缺失的结果保持「未探测」。
                    tracing::warn!("ffprobe 探测线程异常退出");
                }
            }
        }
    });

    results
}

/// 校验文件并构造尚未带元数据的素材骨架。
fn base_asset(path: &Path) -> Result<MediaAsset, String> {
    let name = file_name(path);
    let ext = extension(path).unwrap_or_default();

    let Some(kind_from_ext) = MediaKind::from_extension(&ext) else {
        return Err(format!("{name}：不支持的文件类型 .{ext}"));
    };

    let meta =
        std::fs::metadata(path).map_err(|error| format!("{name}：无法读取文件（{error}）"))?;
    if !meta.is_file() {
        return Err(format!("{name}：不是有效的文件"));
    }

    let size = file_size(path);
    let modified = modified_ms(path);

    Ok(MediaAsset {
        id: Uuid::new_v4(),
        name,
        path: path.to_path_buf(),
        kind: kind_from_ext,
        duration_ms: None,
        width: None,
        height: None,
        fps: None,
        video_codec: None,
        audio_codec: None,
        sample_rate: None,
        channels: None,
        file_size: size,
        source_modified_ms: modified,
        imported_at_ms: now_ms(),
        missing: false,
        thumbnail: thumbnail::cached_path(path, size, modified),
        note: None,
    })
}

fn apply_probe(asset: &mut MediaAsset, data: &ProbeData) {
    if let Some(kind) = data.kind {
        asset.kind = kind;
    }
    asset.duration_ms = data.duration_ms;
    asset.width = data.width;
    asset.height = data.height;
    asset.fps = data.fps;
    asset.video_codec = data.video_codec.clone();
    asset.audio_codec = data.audio_codec.clone();
    asset.sample_rate = data.sample_rate;
    asset.channels = data.channels;
}

/// 一个缩略图生成任务。
#[derive(Clone, Debug)]
pub struct ThumbnailJob {
    pub asset_id: Uuid,
    pub source: PathBuf,
    pub kind: MediaKind,
    pub duration_ms: Option<i64>,
    pub target: PathBuf,
}

/// 缩略图任务结果。
#[derive(Clone, Debug)]
pub struct ThumbnailUpdate {
    pub asset_id: Uuid,
    pub thumbnail: Option<PathBuf>,
    pub error: Option<String>,
}

/// 为缺少缩略图的素材规划任务。
pub fn plan_thumbnails(assets: &[MediaAsset]) -> Vec<ThumbnailJob> {
    assets
        .iter()
        .filter(|asset| {
            !asset.path.as_os_str().is_empty() && !asset.missing && !asset.has_thumbnail()
        })
        .map(|asset| ThumbnailJob {
            asset_id: asset.id,
            source: asset.path.clone(),
            kind: asset.kind,
            duration_ms: asset.duration_ms,
            target: thumbnail::cache_path(&thumbnail::cache_key(
                &asset.path,
                asset.file_size,
                asset.source_modified_ms,
            )),
        })
        .collect()
}

/// 执行缩略图任务（阻塞工作，必须在后台线程运行）。
///
/// 视频抽帧是 CPU 密集的 ffmpeg 调用，串行处理大批素材会很慢，
/// 这里用 3 路并发（再高会让机械硬盘与低配机器明显变慢）。
pub fn generate_thumbnails(jobs: &[ThumbnailJob], ffmpeg: Option<&Ffmpeg>) -> Vec<ThumbnailUpdate> {
    let Some(ffmpeg) = ffmpeg else {
        return jobs
            .iter()
            .map(|job| ThumbnailUpdate {
                asset_id: job.asset_id,
                thumbnail: None,
                error: Some("未检测到 ffmpeg，无法生成缩略图".to_string()),
            })
            .collect();
    };

    let threads = 3.min(jobs.len()).max(1);
    if threads == 1 {
        return jobs.iter().map(|job| run_thumbnail(ffmpeg, job)).collect();
    }

    let chunk = (jobs.len() + threads - 1) / threads;
    let mut updates = Vec::with_capacity(jobs.len());

    std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(chunk.max(1))
            .map(|group| {
                scope.spawn(move || {
                    group
                        .iter()
                        .map(|job| run_thumbnail(ffmpeg, job))
                        .collect::<Vec<_>>()
                })
            })
            .collect();

        for handle in handles {
            match handle.join() {
                Ok(chunk_updates) => updates.extend(chunk_updates),
                Err(_) => tracing::warn!("缩略图生成线程异常退出"),
            }
        }
    });

    updates
}

fn run_thumbnail(ffmpeg: &Ffmpeg, job: &ThumbnailJob) -> ThumbnailUpdate {
    match ffmpeg.generate(&job.source, job.kind, job.duration_ms, &job.target) {
        Ok(()) => ThumbnailUpdate {
            asset_id: job.asset_id,
            thumbnail: Some(job.target.clone()),
            error: None,
        },
        Err(error) => ThumbnailUpdate {
            asset_id: job.asset_id,
            thumbnail: None,
            error: Some(error),
        },
    }
}

/// 在后台线程池中生成缩略图。
pub async fn generate_thumbnails_async(
    jobs: Vec<ThumbnailJob>,
    ffmpeg: Option<Ffmpeg>,
) -> Vec<ThumbnailUpdate> {
    crate::services::runtime()
        .spawn_blocking(move || generate_thumbnails(&jobs, ffmpeg.as_ref()))
        .await
        .unwrap_or_default()
}

/// 重新检查素材源文件是否存在，返回缺失数量。
pub fn refresh_missing(library: &mut crate::media::model::MediaLibrary) -> usize {
    library.check_files()
}

/// 为素材恢复已存在的缩略图缓存（打开项目时使用）。
pub fn restore_thumbnails(assets: &mut [MediaAsset]) {
    for asset in assets {
        if asset.thumbnail.is_some() || asset.path.as_os_str().is_empty() {
            continue;
        }
        asset.thumbnail =
            thumbnail::cached_path(&asset.path, asset.file_size, asset.source_modified_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::thumbnail::Ffmpeg;
    use crate::media::model::MediaLibrary;
    use crate::project::model::Project;
    use crate::project::persistence;
    use crate::timeline::model::Timeline;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("frametale-test-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("创建测试目录");
        dir
    }

    /// 1×1 透明 PNG，用于验证图片导入路径。
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn imports_image_without_ffprobe() {
        let dir = temp_dir("import");
        let file = dir.join("海边日落.png");
        std::fs::write(&file, TINY_PNG).unwrap();

        let mut cache = ProbeCache::default();
        let outcome = import_paths(&[file.clone()], None, &mut cache, &HashSet::new());

        assert_eq!(outcome.errors.len(), 0);
        assert_eq!(outcome.assets.len(), 1);
        let asset = &outcome.assets[0];
        assert_eq!(asset.kind, MediaKind::Image);
        assert_eq!(asset.name, "海边日落.png");
        assert_eq!(asset.duration_ms, Some(5_000));
        assert!(asset.file_size > 0);
        assert!(!asset.missing);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unsupported_and_missing_files() {
        let dir = temp_dir("reject");
        let text = dir.join("说明.txt");
        std::fs::write(&text, b"not media").unwrap();

        let missing = dir.join("不存在.mp4");
        let mut cache = ProbeCache::default();
        let outcome = import_paths(&[text, missing], None, &mut cache, &HashSet::new());

        assert!(outcome.assets.is_empty());
        assert_eq!(outcome.errors.len(), 2);
        assert!(outcome.errors[0].contains("不支持的文件类型"));
        assert!(outcome.errors[1].contains("无法读取文件"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicates_are_skipped_case_insensitively() {
        let dir = temp_dir("dupe");
        let file = dir.join("Clip.PNG");
        std::fs::write(&file, TINY_PNG).unwrap();

        let mut cache = ProbeCache::default();
        let first = import_paths(&[file.clone()], None, &mut cache, &HashSet::new());
        assert_eq!(first.assets.len(), 1);

        let existing: HashSet<String> = first
            .assets
            .iter()
            .map(|asset| normalize_key(&asset.path))
            .collect();
        let lowercase = PathBuf::from(file.to_string_lossy().to_lowercase());
        let second = import_paths(&[lowercase], None, &mut cache, &existing);

        assert!(second.assets.is_empty());
        assert_eq!(second.duplicates.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 端到端验收：真实 ffprobe 探测 + 真实 ffmpeg 缩略图 + 项目保存重开。
    ///
    /// 仅在设置了 `FRAMETALE_ACCEPTANCE_MEDIA`（指向一批真实媒体所在目录）时执行，
    /// 常规 `cargo test` 会直接跳过。
    #[test]
    fn acceptance_real_media_and_project_roundtrip() {
        let Ok(dir) = std::env::var("FRAMETALE_ACCEPTANCE_MEDIA") else {
            return;
        };
        let dir = PathBuf::from(dir);

        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("读取验收素材目录")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && extension(path)
                        .map(|ext| MediaKind::from_extension(&ext).is_some())
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        assert!(paths.len() >= 10, "验收素材不足：{}", paths.len());

        let ffprobe = Ffprobe::detect();
        assert!(ffprobe.is_some(), "验收环境需要 ffprobe");

        let mut cache = ProbeCache::default();
        let outcome = import_paths(&paths, ffprobe.as_ref(), &mut cache, &HashSet::new());
        assert!(outcome.errors.is_empty(), "导入错误：{:?}", outcome.errors);
        assert_eq!(outcome.assets.len(), paths.len());

        // 视频元数据
        let video = outcome
            .assets
            .iter()
            .find(|asset| asset.name == "海边日落.mp4")
            .expect("应导入视频素材");
        assert_eq!(video.kind, MediaKind::Video);
        assert_eq!(video.width, Some(640));
        assert_eq!(video.height, Some(360));
        assert!(video.duration_ms.unwrap_or(0) >= 2_500);
        assert!(video.fps.unwrap_or(0.0) > 29.0);
        assert_eq!(video.video_codec.as_deref(), Some("h264"));

        // 音频元数据
        let audio = outcome
            .assets
            .iter()
            .find(|asset| asset.name == "背景音乐.mp3")
            .expect("应导入音频素材");
        assert_eq!(audio.kind, MediaKind::Audio);
        assert_eq!(audio.audio_codec.as_deref(), Some("mp3"));
        assert_eq!(audio.channels, Some(2));

        // 图片元数据
        let image = outcome
            .assets
            .iter()
            .find(|asset| asset.name == "片尾标题.png")
            .expect("应导入图片素材");
        assert_eq!(image.kind, MediaKind::Image);
        assert_eq!(image.width, Some(640));

        // 第二次导入：全部命中探测缓存，且即使没有 ffprobe 也能恢复元数据
        let cached = import_paths(&paths, None, &mut cache, &HashSet::new());
        assert_eq!(cached.cache_hits, paths.len());
        assert_eq!(cached.assets.len(), paths.len());
        assert_eq!(cached.assets[0].width, outcome.assets[0].width);
        assert_eq!(cached.assets[0].duration_ms, outcome.assets[0].duration_ms);

        // 缩略图：视频与图片必须生成成功。
        // 为验证真实生成流程，先清掉这批素材已有的缓存，强制重新抽取。
        let mut to_generate = outcome.assets.clone();
        for asset in &mut to_generate {
            if let Some(cached) = asset.thumbnail.take() {
                let _ = std::fs::remove_file(cached);
            }
        }
        let ffmpeg = Ffmpeg::detect().expect("验收环境需要 ffmpeg");
        let jobs = plan_thumbnails(&to_generate);
        let updates = generate_thumbnails(&jobs, Some(&ffmpeg));
        let made = updates
            .iter()
            .filter(|update| update.thumbnail.is_some())
            .count();
        assert!(made >= 8, "缩略图生成数量不足：{made}");

        // 项目保存与重新打开
        let project_dir =
            std::env::temp_dir().join(format!("frametale-acceptance-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&project_dir).unwrap();
        let project_path = project_dir.join("验收项目.frametale");

        let mut project = Project::new("验收项目");
        project.settings.width = 1280;
        project.settings.height = 720;
        project.settings.fps = 25.0;

        let mut media = MediaLibrary::new();
        media.add_all(outcome.assets.iter().cloned());

        persistence::save_document(&project_path, &project, &media, &Timeline::new_default())
            .expect("保存项目");
        let loaded = persistence::load_document(&project_path).expect("重新打开项目");

        assert_eq!(
            loaded.schema_version,
            crate::project::model::PROJECT_SCHEMA_VERSION
        );
        assert_eq!(loaded.project.name, "验收项目");
        assert_eq!(loaded.project.settings.width, 1280);
        assert_eq!(loaded.project.settings.fps, 25.0);
        assert_eq!(loaded.media.assets.len(), media.assets.len());
        assert_eq!(loaded.media.assets[0].name, media.assets[0].name);
        assert_eq!(
            loaded.media.assets[0].duration_ms,
            media.assets[0].duration_ms
        );

        // 缩略图是运行期派生数据，不写入项目 JSON
        let raw = std::fs::read_to_string(&project_path).unwrap();
        assert!(!raw.contains("\"thumbnail\""));

        let _ = std::fs::remove_dir_all(&project_dir);
    }

    /// 生成一份可直接 `--open` 打开的预览验收项目。
    ///
    /// 需要 `FRAMETALE_ACCEPTANCE_MEDIA`（真实素材目录）与
    /// `FRAMETALE_ACCEPTANCE_PROJECT_OUT`（输出 .frametale 路径）。
    /// 项目里按顺序放置多段不同分辨率的视频，用于验证播放、跨素材切换与播放头同步。
    #[test]
    fn writes_preview_acceptance_project() {
        let Ok(dir) = std::env::var("FRAMETALE_ACCEPTANCE_MEDIA") else {
            return;
        };
        let Ok(output) = std::env::var("FRAMETALE_ACCEPTANCE_PROJECT_OUT") else {
            return;
        };

        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("读取验收素材目录")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        paths.sort();

        let ffprobe = Ffprobe::detect();
        let mut cache = ProbeCache::default();
        let outcome = import_paths(&paths, ffprobe.as_ref(), &mut cache, &HashSet::new());
        let mut videos: Vec<MediaAsset> = outcome
            .assets
            .into_iter()
            .filter(|asset| asset.kind == MediaKind::Video)
            .collect();
        videos.sort_by(|left, right| left.name.cmp(&right.name));
        assert!(!videos.is_empty(), "验收目录中没有视频素材");

        let mut media = MediaLibrary::new();
        media.add_all(videos.iter().cloned());

        let mut project = Project::new("预览解码验收");
        project.settings.width = 1920;
        project.settings.height = 1080;
        project.settings.fps = 30.0;

        // 视频片段首尾相接，播放时会在不同分辨率 / 帧率的素材之间切换。
        let mut timeline = Timeline::new_default();
        let mut cursor = 0_i64;
        for asset in &videos {
            let duration = asset.duration_ms.unwrap_or(3_000).clamp(1_000, 6_000);
            let clip = crate::timeline::model::Clip::new(
                asset.name.clone(),
                MediaKind::Video,
                cursor,
                duration,
                Some(asset.id),
                false,
            );
            timeline.tracks[1].insert_clip(clip);
            cursor += duration;
        }
        assert!(cursor > 0);

        let output_path = PathBuf::from(&output);
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        persistence::save_document(&output_path, &project, &media, &timeline)
            .expect("保存预览验收项目");
        eprintln!(
            "预览验收项目已写入：{}（{} 个视频片段，总长 {}ms）",
            output_path.display(),
            timeline.tracks[1].clips.len(),
            cursor
        );
    }
}
