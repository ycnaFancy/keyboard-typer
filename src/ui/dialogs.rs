//! 浮层：确认/提示/错误对话框（egui Modal）与击键预览。
//! 只负责呈现与收集按钮动作，状态转换全部交给 `App` 的方法。

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, RichText, Stroke, Vec2,
};

use crate::app::{App, ModalKind};
use crate::ui::theme;

/// 浮层入口：模态对话框优先于预览层。
pub fn show(ctx: &egui::Context, app: &mut App) {
    if app.modal.is_some() {
        app.preview = None;
        confirm_dialog(ctx, app);
    } else if app.preview.is_some() {
        preview_dialog(ctx, app);
    }
}

fn primary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_string())
            .strong()
            .color(theme::on_accent()),
    )
    .fill(theme::accent())
    .stroke(Stroke::NONE)
    .corner_radius(theme::RADIUS_CONTROL)
    .min_size(Vec2::new(88.0, 34.0))
}

fn secondary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_string()).color(theme::accent_strong()))
        .fill(theme::accent_soft())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(theme::RADIUS_CONTROL)
        .min_size(Vec2::new(88.0, 34.0))
}

fn danger_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.to_string())
            .strong()
            .color(Color32::WHITE),
    )
    .fill(theme::danger())
    .stroke(Stroke::NONE)
    .corner_radius(theme::RADIUS_CONTROL)
    .min_size(Vec2::new(88.0, 34.0))
}

fn dialog_frame(_width: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::symmetric(22, 18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 32,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(24, 18, 44, 70),
        })
        .outer_margin(Margin::same(12))
}

// ------------------------------------------------------------------ 确认 / 提示

fn confirm_dialog(ctx: &egui::Context, app: &mut App) {
    let Some(modal) = app.modal.clone() else {
        return;
    };
    let kind = modal.kind;
    let is_confirm = matches!(
        kind,
        ModalKind::ConfirmWarnings | ModalKind::ConfirmLarge | ModalKind::ConfirmClear
    );
    let accent = match kind {
        ModalKind::Error => theme::danger(),
        ModalKind::ConfirmLarge => theme::warning(),
        ModalKind::ConfirmWarnings => theme::warning(),
        ModalKind::ConfirmClear => theme::danger(),
        ModalKind::Info => theme::accent(),
    };
    let badge = match kind {
        ModalKind::Info => "提示",
        ModalKind::Error => "出错",
        ModalKind::ConfirmWarnings => "需要注意",
        ModalKind::ConfirmLarge => "规模确认",
        ModalKind::ConfirmClear => "确认清空",
    };
    let max_width = (ctx.content_rect().width() - 80.0).clamp(280.0, 440.0);
    let mut action: Option<&'static str> = None;
    let modal_frame = dialog_frame(max_width);
    let response = egui::Modal::new(egui::Id::unique("kt-confirm-modal"))
        .frame(modal_frame)
        .backdrop_color(theme::scrim())
        .show(ctx, |ui| {
            ui.set_width(max_width - 44.0);
            ui.set_max_width(max_width - 44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, accent);
                ui.label(
                    RichText::new(modal.title.as_str())
                        .font(FontId::proportional(19.0))
                        .strong()
                        .color(theme::text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(badge).size(11.5).color(accent));
                });
            });
            ui.add_space(theme::GAP_SM);
            ui.add(
                egui::Label::new(
                    RichText::new(modal.message.as_str())
                        .size(14.5)
                        .color(theme::text()),
                )
                .wrap(),
            );
            ui.add_space(theme::GAP_LG);
            ui.horizontal(|ui| {
                let wants_primary_focus = !app.modal_fresh;
                if is_confirm {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let confirm = match kind {
                            ModalKind::ConfirmClear | ModalKind::ConfirmLarge => {
                                danger_button(modal.confirm_label)
                            }
                            _ => primary_button(modal.confirm_label),
                        };
                        let resp = ui.add(confirm);
                        if wants_primary_focus && !resp.has_focus() {
                            resp.request_focus();
                        }
                        if resp.clicked() {
                            action = Some("accept");
                        }
                        if ui.add(secondary_button("取消")).clicked() {
                            action = Some("dismiss");
                        }
                    });
                } else {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let resp = ui.add(primary_button(modal.confirm_label));
                        if wants_primary_focus && !resp.has_focus() {
                            resp.request_focus();
                        }
                        if resp.clicked() {
                            action = Some("accept");
                        }
                    });
                }
            });
        });
    app.modal_fresh = true;
    let backdrop_clicked = response.backdrop_response.clicked();
    let escaped = response.should_close();
    match action {
        Some("accept") => app.modal_accept(),
        Some("dismiss") => app.modal_dismiss(),
        _ => {
            if escaped || (backdrop_clicked && !is_confirm) {
                app.modal_dismiss();
            }
        }
    }
}

// ------------------------------------------------------------------ 击键预览

fn preview_dialog(ctx: &egui::Context, app: &mut App) {
    let Some(state) = app.preview.clone() else {
        return;
    };
    let data = &state.data;
    let screen = ctx.content_rect();
    let max_width = (screen.width() - 48.0).clamp(300.0, 640.0);
    let max_height = (screen.height() - 48.0).clamp(240.0, 560.0);
    let mut close = false;

    let frame = egui::Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::symmetric(20, 16))
        .shadow(egui::epaint::Shadow {
            offset: [0, 10],
            blur: 32,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(24, 18, 44, 70),
        })
        .outer_margin(Margin::same(12));

    let response = egui::Modal::new(egui::Id::unique("kt-preview-modal"))
        .frame(frame)
        .backdrop_color(theme::scrim())
        .show(ctx, |ui| {
            ui.set_width(max_width - 44.0);
            ui.set_max_width(max_width - 44.0);
            ui.set_max_height(max_height - 36.0);

            // 标题栏
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("击键预览")
                        .font(FontId::proportional(19.0))
                        .strong()
                        .color(theme::text()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("预计 {}", data.estimate.duration_text()))
                            .size(12.5)
                            .color(theme::accent_strong()),
                    );
                });
            });
            ui.add_space(6.0);

            // 摘要条
            egui::Frame::new()
                .fill(theme::accent_soft().gamma_multiply(0.6))
                .corner_radius(theme::RADIUS_CONTROL)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("共 {} 个动作", data.total_actions))
                                .size(13.0)
                                .color(theme::accent_strong())
                                .strong(),
                        );
                        ui.label(RichText::new("·").size(13.0).color(theme::muted()));
                        ui.label(
                            RichText::new(data.note.as_str())
                                .size(13.0)
                                .color(theme::secondary()),
                        );
                    });
                });
            if data.shown_actions < data.total_actions {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "只显示前 {} 个动作（共 {} 个），其余内容请开始录入后查看。",
                        data.shown_actions, data.total_actions
                    ))
                    .size(12.5)
                    .color(theme::warning()),
                );
            }
            ui.add_space(6.0);

            // 动作列表（等宽、可滚动）
            let rows_height = (max_height - 230.0).clamp(120.0, 300.0);
            egui::Frame::new()
                .fill(theme::canvas())
                .stroke(Stroke::new(1.0, theme::border()))
                .corner_radius(theme::RADIUS_CONTROL)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("kt-preview-rows")
                        .max_height(rows_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if data.lines.is_empty() {
                                ui.label(
                                    RichText::new("（没有可执行的动作）")
                                        .size(13.5)
                                        .color(theme::muted()),
                                );
                            } else {
                                for (index, label) in data.lines.iter().enumerate() {
                                    ui.label(
                                        RichText::new(format!("{:>4}. {}", index + 1, label))
                                            .font(FontId::new(13.5, FontFamily::Monospace))
                                            .color(theme::text()),
                                    );
                                }
                            }
                        });
                });

            // 标记提示
            if !data.warnings.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("标记提示（共 {} 条）", data.total_warnings))
                        .size(13.0)
                        .strong()
                        .color(theme::warning()),
                );
                ui.add_space(2.0);
                egui::Frame::new()
                    .fill(theme::warning_soft())
                    .corner_radius(theme::RADIUS_CONTROL)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("kt-preview-warnings")
                            .max_height(96.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for item in &data.warnings {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("· {item}"))
                                                .size(12.5)
                                                .color(theme::warning()),
                                        )
                                        .wrap(),
                                    );
                                }
                                if data.shown_warnings < data.total_warnings {
                                    ui.label(
                                        RichText::new(format!(
                                            "· 还有 {} 条未显示",
                                            data.total_warnings - data.shown_warnings
                                        ))
                                        .size(12.5)
                                        .color(theme::warning()),
                                    );
                                }
                            });
                    });
            }

            ui.add_space(theme::GAP_MD);
            ui.separator();
            ui.add_space(theme::GAP_XS);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("预览不会发送任何按键；Esc 关闭")
                        .size(12.0)
                        .color(theme::muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let resp = ui.add(primary_button("关闭"));
                    if !app.modal_fresh && !resp.has_focus() {
                        resp.request_focus();
                    }
                    if resp.clicked() {
                        close = true;
                    }
                });
            });
        });
    app.modal_fresh = true;
    if close || response.should_close() || response.backdrop_response.clicked() {
        app.preview = None;
    }
}
