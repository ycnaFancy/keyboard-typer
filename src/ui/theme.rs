//! 「暮色 dusk」浅色主题：把调色板令牌灌进 egui 的 Style/Visuals，面板代码只引用这里的常量。

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, Visuals,
};

use crate::constants::*;

fn color(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

pub fn canvas() -> Color32 {
    color(CANVAS)
}
pub fn surface() -> Color32 {
    color(SURFACE)
}
pub fn border() -> Color32 {
    color(BORDER)
}
pub fn text() -> Color32 {
    color(TEXT)
}
pub fn secondary() -> Color32 {
    color(SECONDARY)
}
pub fn muted() -> Color32 {
    color(MUTED)
}
pub fn accent() -> Color32 {
    color(ACCENT)
}
pub fn accent_strong() -> Color32 {
    color(ACCENT_STRONG)
}
pub fn accent_soft() -> Color32 {
    color(ACCENT_SOFT)
}
/// 次按钮悬停底色（比 accent_soft 深一档）。
pub fn accent_soft_hover() -> Color32 {
    color(0xE1D6FF)
}
/// 次按钮按下底色（比悬停再深一档）。
pub fn accent_soft_active() -> Color32 {
    color(0xD3C4FF)
}
/// 主按钮按下底色（accent_strong 再深一档）。
pub fn accent_deep() -> Color32 {
    color(0x4A2FA8)
}
/// 禁用控件的底色。
pub fn control_off() -> Color32 {
    color(0xF3F0FA)
}
/// 主色上的文字色。
pub fn on_accent() -> Color32 {
    Color32::WHITE
}
/// 弹窗遮罩与轻阴影。
pub fn scrim() -> Color32 {
    Color32::from_rgba_unmultiplied(18, 17, 22, 92)
}
pub fn selection() -> Color32 {
    color(SELECTION)
}
pub fn danger() -> Color32 {
    color(DANGER)
}
pub fn danger_soft() -> Color32 {
    color(DANGER_SOFT)
}
pub fn success() -> Color32 {
    color(SUCCESS)
}
pub fn success_soft() -> Color32 {
    color(SUCCESS_SOFT)
}
pub fn warning() -> Color32 {
    color(WARNING)
}
pub fn warning_soft() -> Color32 {
    color(WARNING_SOFT)
}

/// 圆角：外框 12px、内控件 8px。
pub const RADIUS_CARD: u8 = 12;
pub const RADIUS_CONTROL: u8 = 8;

/// 间距基准。
pub const GAP_XS: f32 = 4.0;
pub const GAP_SM: f32 = 8.0;
pub const GAP_MD: f32 = 10.0;
pub const GAP_LG: f32 = 14.0;

/// 字体名（与 setup_fonts 里注册的键一致）。
pub const FONT_UI: &str = "ui";
pub const FONT_MONO: &str = "mono";

/// 把系统字体挂到 egui：UI 正文用微软雅黑，等宽用 Consolas。缺字体时静默回退内置字体。
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (key, path, index) in [
        (FONT_UI, "C:\\Windows\\Fonts\\msyh.ttc", 0u32),
        (FONT_UI, "C:\\Windows\\Fonts\\msyhbd.ttc", 1u32),
        (FONT_MONO, "C:\\Windows\\Fonts\\consola.ttf", 0u32),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            fonts
                .font_data
                .insert(format!("{key}-{index}"), std::sync::Arc::new(data));
        }
    }
    // 微软雅黑放 Proportional 最前，Consolas 放 Monospace 最前。
    let ui_keys: Vec<String> = fonts
        .font_data
        .keys()
        .filter(|k| k.starts_with(FONT_UI))
        .cloned()
        .collect();
    if !ui_keys.is_empty() {
        let list = fonts.families.entry(FontFamily::Proportional).or_default();
        for k in ui_keys.iter().rev() {
            list.insert(0, k.clone());
        }
    }
    let mono_keys: Vec<String> = fonts
        .font_data
        .keys()
        .filter(|k| k.starts_with(FONT_MONO))
        .cloned()
        .collect();
    // Monospace：Consolas 打头（数字、代码对齐），后面挂微软雅黑做中文回退，
    // 否则预览列表里的「文本 / 按键 / 等待」在 Consolas 下会变成缺字方框。
    {
        let list = fonts.families.entry(FontFamily::Monospace).or_default();
        for k in mono_keys.into_iter().rev() {
            list.insert(0, k);
        }
        for k in ui_keys {
            if !list.contains(&k) {
                list.push(k);
            }
        }
    }
    ctx.set_fonts(fonts);
}

/// 全局样式：先浅色底，再覆盖控件三态颜色与字号。
pub fn install(ctx: &egui::Context) {
    ctx.set_theme(Theme::Light);
    ctx.all_styles_mut(|style| {
        let mut v = Visuals::light();
        v.dark_mode = false;
        v.override_text_color = Some(text());
        v.weak_text_color = Some(secondary());
        v.window_fill = canvas();
        v.panel_fill = canvas();
        v.extreme_bg_color = surface();
        v.text_edit_bg_color = Some(surface());
        v.faint_bg_color = accent_soft();
        v.selection.bg_fill = selection();
        v.selection.stroke = Stroke::new(1.0, accent_strong());
        v.hyperlink_color = accent();
        v.warn_fg_color = warning();
        v.error_fg_color = danger();
        v.window_corner_radius = CornerRadius::same(RADIUS_CARD);
        v.menu_corner_radius = CornerRadius::same(RADIUS_CONTROL);
        v.widgets.noninteractive = widget(Color32::TRANSPARENT, border(), text(), 0);
        v.widgets.inactive = widget(
            accent_soft(),
            accent_soft(),
            accent_strong(),
            RADIUS_CONTROL,
        );
        v.widgets.hovered = widget(color(0xE1D6FF), accent(), accent_strong(), RADIUS_CONTROL);
        v.widgets.active = widget(
            color(0xD3C4FF),
            accent_strong(),
            accent_strong(),
            RADIUS_CONTROL,
        );
        v.widgets.open = widget(accent_soft(), accent(), accent_strong(), RADIUS_CONTROL);
        style.visuals = v;
        style.text_styles = [
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(15.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(22.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(14.5, FontFamily::Monospace),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(GAP_SM, GAP_SM);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.window_margin = egui::Margin::same(14);
        // 滚动条：细一点、平时淡、悬停才显形，不跟内容抢视线。
        let mut scroll = egui::style::ScrollStyle::thin();
        scroll.bar_width = 8.0;
        scroll.floating_allocated_width = 6.0;
        scroll.dormant_handle_opacity = 0.35;
        scroll.active_handle_opacity = 0.75;
        style.spacing.scroll = scroll;
    });
}

fn widget(bg: Color32, stroke: Color32, fg: Color32, radius: u8) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::new(1.0, stroke),
        fg_stroke: Stroke::new(1.0, fg),
        corner_radius: CornerRadius::same(radius),
        expansion: 0.0,
    }
}

/// 卡片底：白色、1px 边框、12px 圆角、内边距 14×10。
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(surface())
        .stroke(Stroke::new(1.0, border()))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(egui::Margin::symmetric(14, 10))
}
