//! 统一主题系统 —— 与 `assets/UI/frametale-design-reference.html` 中的设计令牌一一对应。
//!
//! 规则：
//! - 表面层级依靠明度区分，不依赖阴影；
//! - 琥珀金只用于三类语义：主操作、播放位置、当前选中；
//! - 所有尺寸、圆角、字体均从本模块取值，不在视图代码中硬编码。

use gpui::{FontWeight, Pixels, Rgba, px, rgb};

/// 设计令牌集合。
///
/// 令牌与设计稿保持完整对应，部分预留令牌供后续版本使用。
#[allow(dead_code)]
pub struct Theme;

#[allow(dead_code)]
impl Theme {
    // ------------------------------------------------------------------
    // 表面
    // ------------------------------------------------------------------
    pub fn bg_primary() -> Rgba {
        rgb(0x17191D)
    }
    pub fn bg_panel() -> Rgba {
        rgb(0x22262D)
    }
    pub fn bg_panel_2() -> Rgba {
        rgb(0x292E36)
    }
    pub fn bg_canvas() -> Rgba {
        rgb(0x0F1114)
    }
    pub fn bg_input() -> Rgba {
        rgb(0x1D2025)
    }
    pub fn bg_hover() -> Rgba {
        rgb(0x2F353F)
    }
    pub fn bg_pressed() -> Rgba {
        rgb(0x383F4B)
    }
    pub fn bg_elevated() -> Rgba {
        rgb(0x2F353F)
    }

    // ------------------------------------------------------------------
    // 强调色（琥珀金）
    // ------------------------------------------------------------------
    pub fn accent() -> Rgba {
        rgb(0xF0B94A)
    }
    pub fn accent_hover() -> Rgba {
        rgb(0xF5C969)
    }
    pub fn accent_pressed() -> Rgba {
        rgb(0xD9A438)
    }
    pub fn accent_dim() -> Rgba {
        rgb(0x3A3528)
    }
    pub fn accent_dim_text() -> Rgba {
        rgb(0x8A7A52)
    }

    // ------------------------------------------------------------------
    // 文字
    // ------------------------------------------------------------------
    pub fn text_primary() -> Rgba {
        rgb(0xE9EAED)
    }
    pub fn text_secondary() -> Rgba {
        rgb(0x9299A5)
    }
    pub fn text_disabled() -> Rgba {
        rgb(0x5A606B)
    }
    pub fn text_inverse() -> Rgba {
        rgb(0x17191D)
    }

    // ------------------------------------------------------------------
    // 描边
    // ------------------------------------------------------------------
    pub fn border() -> Rgba {
        rgb(0x353A43)
    }
    pub fn border_strong() -> Rgba {
        rgb(0x4A505C)
    }
    pub fn border_faint() -> Rgba {
        rgb(0x2A2E36)
    }

    // ------------------------------------------------------------------
    // 状态（低饱和）
    // ------------------------------------------------------------------
    pub fn success() -> Rgba {
        rgb(0x6FBF8B)
    }
    pub fn warning() -> Rgba {
        rgb(0xD98E5A)
    }
    pub fn danger() -> Rgba {
        rgb(0xD9706A)
    }
    pub fn info() -> Rgba {
        rgb(0x7BA3C9)
    }

    // ------------------------------------------------------------------
    // 时间线片段
    // ------------------------------------------------------------------
    pub fn clip_video() -> Rgba {
        rgb(0x2E3A4A)
    }
    pub fn clip_video_edge() -> Rgba {
        rgb(0x4A5F7A)
    }
    pub fn clip_video_bar() -> Rgba {
        rgb(0x7BA3C9)
    }
    pub fn clip_audio() -> Rgba {
        rgb(0x2A3F3A)
    }
    pub fn clip_audio_edge() -> Rgba {
        rgb(0x3F6259)
    }
    pub fn clip_audio_bar() -> Rgba {
        rgb(0x6FBF8B)
    }
    pub fn clip_image() -> Rgba {
        rgb(0x2B3038)
    }
    pub fn clip_image_edge() -> Rgba {
        rgb(0x4A505C)
    }
    pub fn clip_image_bar() -> Rgba {
        rgb(0x9299A5)
    }

    // ------------------------------------------------------------------
    // 轨道与时间线底色
    // ------------------------------------------------------------------
    pub fn lane() -> Rgba {
        rgb(0x1A1D22)
    }
    pub fn lane_v1() -> Rgba {
        rgb(0x1C1F25)
    }
    pub fn lane_border() -> Rgba {
        rgb(0x262A31)
    }

    // ------------------------------------------------------------------
    // 圆角
    // ------------------------------------------------------------------
    pub fn r_clip() -> Pixels {
        px(4.0)
    }
    pub fn r_control() -> Pixels {
        px(6.0)
    }
    pub fn r_panel() -> Pixels {
        px(8.0)
    }
    pub fn r_modal() -> Pixels {
        px(12.0)
    }

    // ------------------------------------------------------------------
    // 字体
    // ------------------------------------------------------------------
    pub const FONT_UI: &'static str = "Segoe UI";
    pub const FONT_MONO: &'static str = "Consolas";

    pub const WEIGHT_NORMAL: FontWeight = FontWeight::NORMAL;
    pub const WEIGHT_MEDIUM: FontWeight = FontWeight::MEDIUM;
    pub const WEIGHT_SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;
}

/// 工作台布局尺寸 —— 单一事实来源（对应设计稿 CSS 变量）。
pub mod layout {
    pub const NAV_H: f32 = 44.0;
    pub const MEDIA_W: f32 = 280.0;
    pub const INSPECTOR_W: f32 = 296.0;
    /// 时间线基准高度（默认三条轨道时的总高度）。
    pub const TIMELINE_H: f32 = 272.0;
    pub const TRACK_HEAD_W: f32 = 168.0;
    pub const TL_TOOLBAR_H: f32 = 40.0;
    pub const RULER_H: f32 = 28.0;
    pub const LANE_V_H: f32 = 56.0;
    pub const LANE_V1_H: f32 = 72.0;
    pub const LANE_A_H: f32 = 56.0;
    pub const HSCROLL_H: f32 = 20.0;
    pub const TRANSPORT_H: f32 = 56.0;
    pub const STATUS_H: f32 = 26.0;

    /// 时间线基准缩放：16 px = 1 s（100%）。
    pub const BASE_PX_PER_SEC: f64 = 16.0;
    pub const MIN_PX_PER_SEC: f64 = 4.0;
    pub const MAX_PX_PER_SEC: f64 = 320.0;
}
