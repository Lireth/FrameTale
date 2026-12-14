//! 统一主题系统。
//!
//! 所有颜色、尺寸、字体都来自这里，面板与控件不得内联硬编码色值。
//! 设计令牌对应 `assets/UI/frametale-design-reference.html` 的 `:root` 变量。

use gpui::{rgb, rgba, App, Global, Rgba};

/// 工作台尺寸令牌，单位为逻辑像素。
pub mod metrics {
    /// 顶部导航 / 菜单栏高度。
    pub const NAV_H: f32 = 44.0;
    /// 媒体库宽度。
    pub const MEDIA_W: f32 = 280.0;
    /// 属性检查器宽度。
    pub const INSPECTOR_W: f32 = 296.0;
    /// 时间线高度。
    pub const TIMELINE_H: f32 = 272.0;
    /// 时间线轨道头宽度。
    pub const TRACK_HEAD_W: f32 = 168.0;
    /// 时间线工具条高度。
    pub const TL_TOOLBAR_H: f32 = 40.0;
    /// 时间线刻度高度。
    pub const RULER_H: f32 = 28.0;
    /// V2 / A1 轨道高度。
    pub const LANE_SECONDARY_H: f32 = 56.0;
    /// V1 主视频轨道高度。
    pub const LANE_PRIMARY_H: f32 = 72.0;
    /// 预览区播放控制条高度。
    pub const TRANSPORT_H: f32 = 56.0;
    /// 底部状态栏高度。
    pub const STATUS_H: f32 = 24.0;
    /// 图标按钮尺寸。
    pub const ICON_BUTTON: f32 = 28.0;
    /// 底部小工具条图标尺寸（预留）。
    #[allow(dead_code)]
    pub const SMALL_ICON_BUTTON: f32 = 22.0;
    /// 时间线默认缩放：16 px 表示 1 秒。
    pub const DEFAULT_PPS: f32 = 16.0;
}

/// 圆角令牌。
pub mod radius {
    pub const CLIP: f32 = 4.0;
    pub const CONTROL: f32 = 6.0;
    pub const PANEL: f32 = 8.0;
    pub const MODAL: f32 = 12.0;
}

/// 间距刻度（2 / 4 / 6 / 8 / 12 / 16 / 20 / 24 / 32 / 40 / 48）。
///
/// 完整刻度用于保证后续面板的间距一致性。
#[allow(dead_code)]
pub mod space {
    pub const S1: f32 = 2.0;
    pub const S2: f32 = 4.0;
    pub const S3: f32 = 6.0;
    pub const S4: f32 = 8.0;
    pub const S5: f32 = 12.0;
    pub const S6: f32 = 16.0;
    pub const S7: f32 = 20.0;
    pub const S8: f32 = 24.0;
    pub const S9: f32 = 32.0;
    pub const S10: f32 = 40.0;
    pub const S11: f32 = 48.0;
}

/// Windows 原生字体链路，无需外部字体资源。
pub const FONT_UI: &str = "Segoe UI Variable Text";
/// 备用 UI 字体。
#[allow(dead_code)]
pub const FONT_UI_FALLBACK: &str = "Segoe UI";
/// 等宽字体，用于时间码与数值。
pub const FONT_MONO: &str = "Cascadia Mono";
/// 备用等宽字体。
#[allow(dead_code)]
pub const FONT_MONO_FALLBACK: &str = "Consolas";

/// 字体字重别名。
#[allow(dead_code)]
pub mod weight {
    use gpui::FontWeight;
    pub const REGULAR: FontWeight = FontWeight::NORMAL;
    pub const MEDIUM: FontWeight = FontWeight::MEDIUM;
    pub const SEMIBOLD: FontWeight = FontWeight::SEMIBOLD;
}

/// 应用主题（深石墨灰 + 琥珀金）。
///
/// 设计令牌保持完整，即使个别色值当前版本尚未使用。
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Theme {
    // 表面：层级依靠明度，不依赖阴影
    pub bg_primary: Rgba,
    pub bg_panel: Rgba,
    pub bg_panel_2: Rgba,
    pub bg_canvas: Rgba,
    pub bg_input: Rgba,
    pub bg_hover: Rgba,
    pub bg_pressed: Rgba,
    pub bg_elevated: Rgba,

    // 强调色：仅用于主操作、播放位置、当前选中
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_pressed: Rgba,
    pub accent_dim: Rgba,
    pub accent_dim_text: Rgba,

    // 文字
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_disabled: Rgba,
    pub text_inverse: Rgba,

    // 描边
    pub border: Rgba,
    pub border_strong: Rgba,
    pub border_faint: Rgba,

    // 状态色（低饱和）
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    pub info: Rgba,

    // 时间线片段
    pub clip_video: Rgba,
    pub clip_video_edge: Rgba,
    pub clip_video_bar: Rgba,
    pub clip_audio: Rgba,
    pub clip_audio_edge: Rgba,
    pub clip_audio_bar: Rgba,
    pub clip_image: Rgba,
    pub clip_image_edge: Rgba,
    pub clip_image_bar: Rgba,

    // 轨道底色
    pub lane: Rgba,
    pub lane_primary: Rgba,

    // 预览画面上的叠加层（半透明，保证画面变化时依然可读）
    pub preview_overlay: Rgba,

    // 窗口标题栏按钮
    pub caption_close_hover: Rgba,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    /// 深色主题（应用唯一主题）。
    pub fn dark() -> Self {
        Self {
            bg_primary: rgb(0x17191D),
            bg_panel: rgb(0x22262D),
            bg_panel_2: rgb(0x292E36),
            bg_canvas: rgb(0x0F1114),
            bg_input: rgb(0x1D2025),
            bg_hover: rgb(0x2F353F),
            bg_pressed: rgb(0x383F4B),
            bg_elevated: rgb(0x2F353F),

            accent: rgb(0xF0B94A),
            accent_hover: rgb(0xF5C969),
            accent_pressed: rgb(0xD9A438),
            accent_dim: rgb(0x3A3528),
            accent_dim_text: rgb(0x8A7A52),

            text_primary: rgb(0xE9EAED),
            text_secondary: rgb(0x9299A5),
            text_disabled: rgb(0x5A606B),
            text_inverse: rgb(0x17191D),

            border: rgb(0x353A43),
            border_strong: rgb(0x4A505C),
            border_faint: rgb(0x2A2E36),

            success: rgb(0x6FBF8B),
            warning: rgb(0xD98E5A),
            danger: rgb(0xD9706A),
            info: rgb(0x7BA3C9),

            clip_video: rgb(0x2E3A4A),
            clip_video_edge: rgb(0x4A5F7A),
            clip_video_bar: rgb(0x7BA3C9),
            clip_audio: rgb(0x2A3F3A),
            clip_audio_edge: rgb(0x3F6259),
            clip_audio_bar: rgb(0x6FBF8B),
            clip_image: rgb(0x2B3038),
            clip_image_edge: rgb(0x4A505C),
            clip_image_bar: rgb(0x9299A5),

            lane: rgb(0x1A1D22),
            lane_primary: rgb(0x1C1F25),

            preview_overlay: rgba(0x0B0D10CC),

            caption_close_hover: rgb(0xC42B1C),
        }
    }

    /// 写入全局主题。
    pub fn init(cx: &mut App) {
        cx.set_global(Theme::dark());
    }

    /// 读取全局主题。
    pub fn global(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }
}
