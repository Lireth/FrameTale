//! 播放推进逻辑（纯函数，便于测试）。
//!
//! 当前阶段只推进时间线播放头，不做视频解码；解码将在剪辑引擎阶段接入。

/// 单帧推进结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advance {
    /// 新的播放头位置。
    pub playhead_ms: i64,
    /// 是否仍在播放（到片尾自动停止）。
    pub playing: bool,
}

/// 按经过时间推进播放头。
pub fn advance(playhead_ms: i64, delta_ms: i64, duration_ms: i64) -> Advance {
    let duration_ms = duration_ms.max(0);
    let next = playhead_ms + delta_ms.max(0);
    if next >= duration_ms {
        Advance {
            playhead_ms: duration_ms,
            playing: false,
        }
    } else {
        Advance {
            playhead_ms: next,
            playing: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_until_end() {
        let step = advance(0, 33, 1_000);
        assert_eq!(step.playhead_ms, 33);
        assert!(step.playing);

        let end = advance(990, 33, 1_000);
        assert_eq!(end.playhead_ms, 1_000);
        assert!(!end.playing);
    }

    #[test]
    fn zero_duration_stops_immediately() {
        let step = advance(0, 16, 0);
        assert_eq!(step.playhead_ms, 0);
        assert!(!step.playing);
    }
}
