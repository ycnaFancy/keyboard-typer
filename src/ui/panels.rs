//! 主面板：头部（标题、版本、吉祥物）、可折叠说明、参数卡、动作区、输入框与页脚。
//! 面板只读 `App` 的字段并调用它的事件方法；不直接碰引擎线程。

use eframe::egui::{self, Align, Color32, FontId, Layout, Margin, RichText, Stroke, Vec2};

use crate::app::{App, BannerKind, HeadlineKind};
use crate::constants::*;
use crate::persist;
use crate::settings::{MODE_BLOCK, MODE_LINE};
use crate::ui::mascot::{self, MascotKind};
use crate::ui::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    CharDelay,
    EnterDelay,
    Repeat,
    Countdown,
    LineWait,
}

impl Param {
    pub fn bounds(self) -> (i64, i64) {
        match self {
            Param::CharDelay => (CHAR_DELAY_RANGE_MS.0 as i64, CHAR_DELAY_RANGE_MS.1 as i64),
            Param::EnterDelay => (ENTER_DELAY_RANGE_MS.0 as i64, ENTER_DELAY_RANGE_MS.1 as i64),
            Param::Repeat => (REPEAT_RANGE.0 as i64, REPEAT_RANGE.1 as i64),
            Param::Countdown => (COUNTDOWN_RANGE.0 as i64, COUNTDOWN_RANGE.1 as i64),
            Param::LineWait => (LINE_WAIT_RANGE_MS.0 as i64, LINE_WAIT_RANGE_MS.1 as i64),
        }
    }
    pub fn default_value(self) -> u32 {
        match self {
            Param::CharDelay => DEFAULT_CHAR_DELAY_MS,
            Param::EnterDelay => DEFAULT_ENTER_DELAY_MS,
            Param::Repeat => DEFAULT_REPEAT,
            Param::Countdown => DEFAULT_COUNTDOWN_SECONDS,
            Param::LineWait => 0,
        }
    }
    pub fn suffix(self) -> &'static str {
        match self {
            Param::Repeat => " 次",
            Param::Countdown => " 秒",
            _ => " ms",
        }
    }
}

/// 参数卡数值落盘口径：区间内取夹紧值，区间外回落默认值。
pub fn resolve_param(kind: Param, raw: i64) -> u32 {
    let (lo, hi) = kind.bounds();
    if raw < lo || raw > hi {
        kind.default_value()
    } else {
        raw as u32
    }
}

/// 主面板入口：铺满整个根 Ui。
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(theme::canvas())
                .inner_margin(Margin::symmetric(16, 12)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("kt-main-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    header(app, ui);
                    usage(app, ui);
                    params_card(app, ui);
                    action_area(app, ui);
                    if let Some(banner) = app.banner.clone() {
                        banner_bar(app, ui, &banner);
                    }
                    editor(app, ui);
                    resume_row(app, ui);
                    footer(ui);
                });
        });
}

// ------------------------------------------------------------------ 头部

fn header(app: &mut App, ui: &mut egui::Ui) {
    let width = ui.available_width();
    let compact = width < 520.0;
    let mascot_size: f32 = if compact { 84.0 } else { 112.0 };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(APP_DISPLAY_NAME)
                    .font(FontId::proportional(24.0))
                    .strong()
                    .color(theme::text()),
            );
            ui.add_space(1.0);
            ui.label(
                RichText::new(format!("v{APP_VERSION} · {APP_SUMMARY}"))
                    .size(12.0)
                    .color(theme::secondary()),
            );
            ui.add_space(4.0);
            mascot_switch(app, ui);
        });
        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            mascot_slot(app, ui, mascot_size);
        });
    });
    ui.add_space(theme::GAP_XS);
}

fn mascot_slot(app: &mut App, ui: &mut egui::Ui, size: f32) {
    let now = app.anim_ms(true);
    app.sync_mascot(now);
    let Some(lib) = app.lib.as_ref() else {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), size * 0.3, theme::accent_soft());
        return;
    };
    let kind = app.anim.kind();
    let (response, frame_name) =
        mascot::draw(ui, lib, &mut app.anim, now, size, Some(theme::surface()));
    if response.clicked() {
        app.anim.click(now);
    }
    let tip = mascot::describe_state(kind, frame_name);
    response.on_hover_text(tip);
}

fn mascot_switch(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for kind in [MascotKind::Clawd, MascotKind::Deepy] {
            let selected = app.anim.kind() == kind;
            let label = if kind == MascotKind::Clawd {
                "Clawd"
            } else {
                "Deepy"
            };
            let (fill, fg, stroke) = if selected {
                (
                    theme::accent_soft(),
                    theme::accent_strong(),
                    theme::accent(),
                )
            } else {
                (Color32::TRANSPARENT, theme::secondary(), theme::border())
            };
            let button = egui::Button::new(RichText::new(label).size(12.0).color(fg))
                .fill(fill)
                .stroke(Stroke::new(1.0, stroke))
                .corner_radius(theme::RADIUS_CONTROL)
                .min_size(Vec2::new(56.0, 24.0));
            if ui.add(button).clicked() && !selected {
                app.set_mascot(kind);
            }
        }
        ui.label(
            RichText::new("点一下吉祥物有惊喜")
                .size(12.0)
                .color(theme::muted()),
        );
    });
}

// ------------------------------------------------------------------ 说明

fn usage(app: &mut App, ui: &mut egui::Ui) {
    let open = app.usage_open;
    let header = egui::Button::new(
        RichText::new(if open {
            "收起使用说明"
        } else {
            "展开使用说明"
        })
        .size(12.5)
        .color(theme::secondary()),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE);
    if ui.add(header).clicked() {
        app.usage_open = !open;
    }
    if app.usage_open {
        egui::Frame::new()
            .fill(theme::accent_soft().gamma_multiply(0.55))
            .corner_radius(theme::RADIUS_CONTROL)
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for line in INFO_TEXT.lines() {
                    ui.label(RichText::new(line).size(12.5).color(theme::secondary()));
                }
            });
    }
}

// ------------------------------------------------------------------ 参数卡

fn params_card(app: &mut App, ui: &mut egui::Ui) {
    let editable = app.can_edit();
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_enabled_ui(editable, |ui| {
            ui.horizontal_wrapped(|ui| {
                param_field(app, ui, "每字间隔", Param::CharDelay, |s, v| {
                    s.char_delay_ms = v
                });
                param_field(app, ui, "回车间隔", Param::EnterDelay, |s, v| {
                    s.enter_delay_ms = v
                });
                param_field(app, ui, "重复次数", Param::Repeat, |s, v| s.repeat = v);
                param_field(app, ui, "倒计时", Param::Countdown, |s, v| {
                    s.countdown = v
                });
            });
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut app.settings.typing.bypass_ime,
                    "绕过输入法(避免中文输入法拦截英文)",
                );
                ui.checkbox(&mut app.settings.lock_target, "锁定目标窗口（推荐）");
                ui.checkbox(
                    &mut app.settings.typing.parse_keys,
                    "解析按键标记（如 {TAB} 跳格、{CTRL+A} 全选、{WAIT 500} 等待）",
                );
            });
            ui.add_space(4.0);
            let line_mode = app.settings.typing.is_line_mode();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("模式").color(theme::secondary()));
                if ui.radio(!line_mode, "整段").clicked() && line_mode {
                    app.settings.typing.mode = MODE_BLOCK.to_string();
                }
                if ui.radio(line_mode, "逐行").clicked() && !line_mode {
                    app.settings.typing.mode = MODE_LINE.to_string();
                }
                if line_mode {
                    ui.add_space(theme::GAP_SM);
                    line_fields(app, ui);
                }
            });
            if app.settings.typing.is_line_mode() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("逐行时跳过:").color(theme::secondary()));
                    ui.checkbox(&mut app.settings.typing.line.skip_blank, "空行");
                    ui.checkbox(&mut app.settings.typing.line.skip_comment, "# 注释行");
                });
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let stats = &app.estimate_line;
            let bad =
                stats.contains("未知") || stats.starts_with("无效") || stats.starts_with("无法");
            let color = if bad {
                theme::warning()
            } else {
                theme::secondary()
            };
            ui.label(RichText::new(stats).size(13.0).color(color));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("预览击键")
                    .on_hover_text("查看实际会发出的动作序列，不发送任何按键")
                    .clicked()
                {
                    app.open_preview();
                }
            });
        });
    });
}

fn param_field(
    app: &mut App,
    ui: &mut egui::Ui,
    label: &str,
    kind: Param,
    set: fn(&mut crate::settings::TypingSettings, u32),
) {
    let mut value = match kind {
        Param::CharDelay => app.settings.typing.char_delay_ms,
        Param::EnterDelay => app.settings.typing.enter_delay_ms,
        Param::Repeat => app.settings.typing.repeat,
        Param::Countdown => app.settings.typing.countdown,
        Param::LineWait => app.settings.typing.line.wait_ms,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(label).color(theme::secondary()));
        let before = value;
        let mut stage: i64 = value as i64;
        let response = ui.add(
            egui::DragValue::new(&mut stage)
                .speed(1.0)
                .range(i64::MIN..=i64::MAX)
                .suffix(kind.suffix())
                .min_size(Vec2::new(48.0, 26.0)),
        );
        if response.changed() {
            value = resolve_param(kind, stage);
        }
        if value != before {
            set(&mut app.settings.typing, value);
        }
    });
}

fn line_fields(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("行尾动作:").color(theme::secondary()));
        let current_slug = app.settings.typing.line.per_line_action.clone();
        let current = crate::settings::line_action_label(&current_slug);
        egui::ComboBox::from_id_salt("kt-line-action")
            .width(78.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for choice in LINE_ACTION_CHOICES {
                    let is_current = if choice == "无" {
                        crate::model::parse_line_action(&current_slug)
                            .ok()
                            .flatten()
                            .is_none()
                    } else {
                        current_slug == choice
                    };
                    if ui.selectable_label(is_current, choice).clicked() {
                        app.settings.typing.line.per_line_action = match choice {
                            "无" => crate::model::LINE_ACTION_NONE.to_string(),
                            other => other.to_string(),
                        };
                    }
                }
            });
        param_field(app, ui, "间隔(ms):", Param::LineWait, |s, v| {
            s.line.wait_ms = v
        });
        ui.checkbox(&mut app.settings.typing.line.act_on_last, "末行也执行");
    });
}

// ------------------------------------------------------------------ 动作区

fn action_area(app: &mut App, ui: &mut egui::Ui) {
    use crate::engine::TypingState;
    ui.add_space(theme::GAP_SM);
    ui.horizontal_wrapped(|ui| {
        let state = app.state();
        let running = state.is_active();

        let start_fill = if running {
            theme::control_off()
        } else {
            theme::accent()
        };
        let start_fg = if running {
            theme::muted()
        } else {
            theme::on_accent()
        };
        let start = egui::Button::new(RichText::new("开始录入 (F6)").strong().color(start_fg))
            .fill(start_fill)
            .stroke(Stroke::NONE)
            .corner_radius(theme::RADIUS_CONTROL)
            .min_size(Vec2::new(118.0, 34.0));
        if ui.add_enabled(!running, start).clicked() {
            app.start_typing(false);
        }

        let paused = state == TypingState::Paused;
        let pause_label = if paused { "继续 (F7)" } else { "暂停 (F7)" };
        let pause_enabled = state == TypingState::Typing || paused;
        let pause = egui::Button::new(RichText::new(pause_label).color(if pause_enabled {
            theme::accent_strong()
        } else {
            theme::muted()
        }))
        .fill(if pause_enabled {
            theme::accent_soft()
        } else {
            theme::control_off()
        })
        .stroke(Stroke::NONE)
        .corner_radius(theme::RADIUS_CONTROL)
        .min_size(Vec2::new(96.0, 34.0));
        if ui.add_enabled(pause_enabled, pause).clicked() {
            app.toggle_pause();
        }

        let stop_enabled = running;
        let stop = egui::Button::new(RichText::new("停止 (ESC)").color(if stop_enabled {
            theme::accent_strong()
        } else {
            theme::muted()
        }))
        .fill(if stop_enabled {
            theme::accent_soft()
        } else {
            theme::control_off()
        })
        .stroke(Stroke::NONE)
        .corner_radius(theme::RADIUS_CONTROL)
        .min_size(Vec2::new(100.0, 34.0));
        if ui.add_enabled(stop_enabled, stop).clicked() {
            app.stop_typing();
        }
    });
    ui.add_space(theme::GAP_XS);
    ui.horizontal(|ui| {
        let editable = app.can_edit();
        let secondary = |label: &str, enabled: bool| {
            egui::Button::new(RichText::new(label).color(if enabled {
                theme::accent_strong()
            } else {
                theme::muted()
            }))
            .fill(if enabled {
                theme::accent_soft()
            } else {
                theme::control_off()
            })
            .stroke(Stroke::NONE)
            .corner_radius(theme::RADIUS_CONTROL)
            .min_size(Vec2::new(84.0, 30.0))
        };
        if ui
            .add_enabled(editable, secondary("清空文本", editable))
            .on_hover_text("清空输入框；超过 200 字会先确认")
            .clicked()
        {
            app.request_clear();
        }
        if ui
            .add_enabled(editable, secondary("恢复默认设置", editable))
            .on_hover_text("恢复节奏参数、勾选项与模式；文本框内容与吉祥物选择保留")
            .clicked()
        {
            let defaults = persist::AppSettings::default();
            if app.settings.typing == defaults.typing
                && app.settings.lock_target == defaults.lock_target
            {
                app.hint("已是默认设置", "当前参数就是默认值，无需恢复");
            } else {
                app.restore_defaults();
                app.hint("已恢复默认设置", "节奏参数、勾选项与模式已恢复为默认值");
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            status_badge(app, ui);
        });
    });
    ui.add_space(theme::GAP_SM);

    let (text, kind) = (app.headline.clone(), app.headline_kind);
    let mut rich = RichText::new(text);
    match kind {
        HeadlineKind::Countdown => {
            rich = rich
                .font(FontId::proportional(22.0))
                .strong()
                .color(theme::danger());
        }
        HeadlineKind::Notice => {
            rich = rich.size(15.0).color(theme::warning());
        }
        HeadlineKind::Hint => {
            rich = rich.size(13.0).color(theme::secondary());
        }
    }
    ui.add(egui::Label::new(rich).wrap());
    ui.add_space(theme::GAP_XS);
    progress_bar(app, ui);
}

fn status_badge(app: &App, ui: &mut egui::Ui) {
    use crate::engine::TypingState;
    let state = app.state();
    let (dot, fg, bg) = match state {
        TypingState::Typing | TypingState::Countdown => (
            theme::accent(),
            theme::accent_strong(),
            theme::accent_soft(),
        ),
        TypingState::Paused => (theme::warning(), theme::warning(), theme::warning_soft()),
        TypingState::Finished => (theme::success(), theme::success(), theme::success_soft()),
        TypingState::Failed => (theme::danger(), theme::danger(), theme::danger_soft()),
        _ => (theme::muted(), theme::secondary(), theme::control_off()),
    };
    egui::Frame::new()
        .fill(bg)
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.5, dot);
                ui.label(RichText::new(&app.status).size(12.5).color(fg));
            });
        });
}

fn progress_bar(app: &App, ui: &mut egui::Ui) {
    let Some(frac) = app.progress_fraction() else {
        return;
    };
    let total = app.engine.total();
    let done = app.engine.cursor();
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), egui::Sense::hover());
    let bar = egui::Rect::from_min_size(rect.left_top(), Vec2::new(rect.width(), 6.0));
    let radius = egui::CornerRadius::same(3);
    let p = ui.painter();
    p.rect_filled(bar, radius, theme::accent_soft());
    if frac > 0.0 {
        let filled = egui::Rect::from_min_size(
            bar.min,
            Vec2::new((bar.width() * frac).max(3.0), bar.height()),
        );
        p.rect_filled(filled, radius, theme::accent());
    }
    p.text(
        egui::pos2(rect.left(), rect.top() + 12.0),
        egui::Align2::LEFT_TOP,
        format!("进度 {done}/{total}"),
        FontId::proportional(11.5),
        theme::secondary(),
    );
}

// ------------------------------------------------------------------ 横幅

fn banner_bar(app: &mut App, ui: &mut egui::Ui, banner: &crate::app::Banner) {
    let (bg, stroke, fg, title) = match banner.kind {
        BannerKind::Error => (
            theme::danger_soft(),
            theme::danger(),
            theme::danger(),
            "录入出错",
        ),
        BannerKind::Privilege => (
            theme::warning_soft(),
            theme::warning(),
            theme::warning(),
            "需要更高权限",
        ),
    };
    let mut restart_clicked = false;
    let mut dismiss_clicked = false;
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke.gamma_multiply(0.45)))
        .corner_radius(theme::RADIUS_CONTROL)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong().color(fg));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("关闭提示").clicked() {
                        dismiss_clicked = true;
                    }
                });
            });
            ui.add(egui::Label::new(RichText::new(&banner.text).color(fg)).wrap());
            if banner.kind == BannerKind::Privilege {
                ui.horizontal(|ui| {
                    let yes = egui::Button::new(
                        RichText::new("以管理员身份重启")
                            .strong()
                            .color(theme::on_accent()),
                    )
                    .fill(theme::accent())
                    .stroke(Stroke::NONE)
                    .corner_radius(theme::RADIUS_CONTROL);
                    if ui.add(yes).clicked() {
                        restart_clicked = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("暂不重启").color(theme::accent_strong()),
                            )
                            .fill(theme::surface())
                            .stroke(Stroke::new(1.0, theme::border())),
                        )
                        .clicked()
                    {
                        dismiss_clicked = true;
                    }
                });
            }
        });
    if restart_clicked {
        app.restart_admin();
    } else if dismiss_clicked {
        app.dismiss_banner();
    }
}

// ------------------------------------------------------------------ 输入框

pub fn editor_id() -> egui::Id {
    egui::Id::unique("kt-main-editor")
}

fn editor(app: &mut App, ui: &mut egui::Ui) {
    let editable = app.can_edit();
    let id = editor_id();
    let ctx = ui.ctx().clone();
    if app.reset_undo {
        // 程序性清空：丢弃旧撤销栈，旧内容不能被撤销回来。
        if let Some(mut state) = egui::widgets::text_edit::TextEditState::load(&ctx, id) {
            state.clear_undoer();
            state.cursor.set_char_range(None);
            state.store(&ctx, id);
        }
        app.reset_undo = false;
    }
    let mut menu_cmd: Option<EditorCommand> = None;
    let frame = egui::Frame::new()
        .fill(theme::surface())
        .stroke(Stroke::new(1.0, theme::border()))
        .corner_radius(theme::RADIUS_CARD)
        .inner_margin(Margin::same(6));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical()
            .id_salt("kt-editor-scroll")
            .max_height(180.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let edit = egui::TextEdit::multiline(&mut app.text)
                    .id(id)
                    .font(FontId::new(14.5, egui::FontFamily::Monospace))
                    .text_color(theme::text())
                    .desired_rows(7)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 6))
                    .frame(egui::Frame::NONE)
                    .interactive(editable)
                    .hint_text(
                        RichText::new("在这里粘贴或输入要录入的文本…").color(theme::muted()),
                    );
                let out = edit.show(ui);
                if editable {
                    out.response.context_menu(|ui| {
                        menu_cmd = context_menu_contents(app, ui);
                    });
                }
            });
    });
    if let Some(cmd) = menu_cmd {
        run_editor_command(app, &ctx, cmd);
    }
    if let Some(hint) = app.marker_hint.clone() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("提示")
                    .size(12.5)
                    .strong()
                    .color(theme::accent()),
            );
            ui.label(RichText::new(hint).size(12.5).color(theme::secondary()));
        });
    }
    if !editable {
        ui.label(
            RichText::new("录入进行中：文本框暂时只读，结束后可继续编辑")
                .size(12.0)
                .color(theme::muted()),
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorCommand {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Clear,
}

/// 右键菜单项的可用性：纯函数，方便单测。只读模式下只有复制与全选可用。
pub fn command_enabled(
    cmd: EditorCommand,
    editable: bool,
    has_undo: bool,
    has_redo: bool,
    selected: bool,
) -> bool {
    match cmd {
        EditorCommand::Undo => editable && has_undo,
        EditorCommand::Redo => editable && has_redo,
        EditorCommand::Cut => editable && selected,
        EditorCommand::Copy => selected,
        EditorCommand::Paste => editable,
        EditorCommand::SelectAll => true,
        EditorCommand::Clear => editable,
    }
}

fn context_menu_contents(app: &mut App, ui: &mut egui::Ui) -> Option<EditorCommand> {
    let editable = app.can_edit();
    let id = editor_id();
    let state = egui::widgets::text_edit::TextEditState::load(ui.ctx(), id);
    let mut selected = false;
    let (mut has_undo, mut has_redo) = (false, false);
    if let Some(state) = state.as_ref() {
        let current = current_undo_state(app, state);
        let undoer = state.undoer();
        has_undo = undoer.has_undo(&current);
        has_redo = undoer.has_redo(&current);
        if let Some(range) = state.cursor.char_range() {
            selected = !range.slice_str(&app.text).is_empty();
        }
    }
    let mut cmd = None;
    let mut item = |ui: &mut egui::Ui, c: EditorCommand, label: &str| {
        let enabled = command_enabled(c, editable, has_undo, has_redo, selected);
        if ui
            .add_enabled(enabled, egui::Button::new(label).frame_when_inactive(false))
            .clicked()
        {
            cmd = Some(c);
        }
    };
    item(ui, EditorCommand::Undo, "撤销");
    item(ui, EditorCommand::Redo, "重做");
    ui.separator();
    item(ui, EditorCommand::Cut, "剪切");
    item(ui, EditorCommand::Copy, "复制");
    item(ui, EditorCommand::Paste, "粘贴");
    item(ui, EditorCommand::SelectAll, "全选");
    ui.separator();
    item(ui, EditorCommand::Clear, "清空");
    cmd
}

fn current_undo_state(
    app: &App,
    state: &egui::widgets::text_edit::TextEditState,
) -> (egui::text::CCursorRange, String) {
    let len = app.text.chars().count();
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::new(len)));
    (range, app.text.clone())
}

/// 菜单命令：撤销/重做走 TextEdit 同一份撤销栈；剪切/复制/粘贴/全选操作同一份选区与系统剪贴板。
pub fn run_editor_command(app: &mut App, ctx: &egui::Context, cmd: EditorCommand) {
    let editable = app.can_edit();
    let id = editor_id();
    match cmd {
        EditorCommand::Undo | EditorCommand::Redo if editable => {
            let Some(mut state) = egui::widgets::text_edit::TextEditState::load(ctx, id) else {
                return;
            };
            let current = current_undo_state(app, &state);
            let mut undoer = state.undoer();
            let next = if cmd == EditorCommand::Undo {
                undoer.undo(&current).cloned()
            } else {
                undoer.redo(&current).cloned()
            };
            if let Some((range, text)) = next {
                app.text = text;
                state.cursor.set_char_range(Some(range));
                state.set_undoer(undoer);
                state.store(ctx, id);
            }
        }
        EditorCommand::SelectAll => {
            let mut state =
                egui::widgets::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
            let len = app.text.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(len),
                )));
            state.store(ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
        }
        EditorCommand::Copy | EditorCommand::Cut => {
            let Some(mut state) = egui::widgets::text_edit::TextEditState::load(ctx, id) else {
                return;
            };
            let Some(range) = state.cursor.char_range() else {
                return;
            };
            let text = range.slice_str(&app.text).to_string();
            if text.is_empty() {
                return;
            }
            ctx.copy_text(text);
            if cmd == EditorCommand::Cut && editable {
                let sorted = range.as_sorted_char_range();
                let byte = |ci: usize| {
                    app.text
                        .char_indices()
                        .nth(ci)
                        .map(|(i, _)| i)
                        .unwrap_or(app.text.len())
                };
                let (a, b) = (byte(sorted.start.0), byte(sorted.end.0));
                app.text.replace_range(a..b, "");
                let caret = egui::text::CCursor::new(sorted.start.0);
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(caret)));
                state.store(ctx, id);
            }
        }
        EditorCommand::Paste if editable => {
            ctx.memory_mut(|m| m.request_focus(id));
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        EditorCommand::Clear if editable => app.request_clear(),
        _ => {}
    }
}

// ------------------------------------------------------------------ 断点 / 页脚

fn resume_row(app: &mut App, ui: &mut egui::Ui) {
    if let Some(label) = app.resume_label() {
        ui.add_space(theme::GAP_XS);
        let btn = egui::Button::new(
            RichText::new(format!("继续上次录入 · {label}")).color(theme::accent_strong()),
        )
        .fill(theme::accent_soft())
        .stroke(Stroke::new(1.0, theme::accent()))
        .corner_radius(theme::RADIUS_CONTROL)
        .min_size(Vec2::new(200.0, 32.0));
        if ui
            .add(btn)
            .on_hover_text("从上次停下的位置继续，已输入的内容不会重复")
            .clicked()
        {
            app.resume_typing();
        }
    }
}

fn footer(ui: &mut egui::Ui) {
    ui.add_space(theme::GAP_SM);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "© {APP_COPYRIGHT_YEAR} {APP_AUTHOR} · 以 MIT 许可证开源 · 请仅在你有权操作的窗口中使用"
            ))
            .size(11.5)
            .color(theme::muted()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("keyboard-typer v{APP_VERSION}")).size(11.5).color(theme::muted()));
        });
    });
}
