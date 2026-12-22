//! 纯数据预览与耗时估算：只反映「实际会执行的动作」。
//!
//! 规则（手册 §4.1 / §7-3）：
//! * 整段 + 解析关：逐字/回车（字面），标记不参与；
//! * 整段 + 解析开：`parse_script` 的程序；
//! * 逐行：行程序（含行尾动作与行间等待，始终解析按键标记）。
//!
//! 预览只展示前 `PREVIEW_MAX_ACTIONS` 个动作、前 `PREVIEW_MAX_WARNINGS` 条告警。

use crate::constants::*;
use crate::keymap;
use crate::model::{Step, normalized_text};
use crate::script::ParseWarning;
use crate::settings::TypingSettings;

/// 预览动作上限。
pub const PREVIEW_MAX_ACTIONS: usize = 300;
/// 预览告警上限。
pub const PREVIEW_MAX_WARNINGS: usize = 50;

/// 把一个动作格式化成人能读的一行。
pub fn describe_step(step: &Step) -> String {
    match step {
        Step::Text(text) => format_text(text),
        Step::Key { vk, mods, repeat } => format_key(*vk, mods.vks(), *repeat),
        Step::Wait { ms } => format!("等待 {ms} ms"),
    }
}

/// 文本动作的展示：可见字符原样，控制字符/空格转义显示。
pub fn format_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:04X}}}", c as u32)),
            c => out.push(c),
        }
    }
    format!("文本 {out:?}")
        .replace("\\\"", "\"")
        .replace("\\\\n", "\\n")
}

/// 按键动作的展示：`Ctrl+Shift+A ×3`。
pub fn format_key(vk: u16, mods: &[u16], repeat: u16) -> String {
    let mut parts: Vec<String> = Vec::new();
    for m in mods {
        parts.push(keymap::display(*m).unwrap_or_else(|| format!("VK_{m:02X}")));
    }
    parts.push(keymap::display(vk).unwrap_or_else(|| format!("VK_{vk:02X}")));
    let mut out = format!("按键 {}", parts.join("+"));
    if repeat > 1 {
        out.push_str(&format!(" ×{repeat}"));
    }
    out
}

/// 告警的展示（整段解析）。
pub fn format_warning(w: &ParseWarning) -> String {
    format!(
        "第 {} 字符：{}（原样保留 {:?}）",
        w.position + 1,
        w.message,
        w.token
    )
}

/// 告警的展示（逐行解析，行号 1 基）。
pub fn format_line_warning(line: usize, w: &ParseWarning) -> String {
    format!(
        "第 {line} 行第 {} 字符：{}（原样保留 {:?}）",
        w.position + 1,
        w.message,
        w.token
    )
}

/// 耗时估算。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// 预计总时长（秒），不含倒计时、重试与暂停。
    pub seconds: f64,
    /// 总动作数（含重复轮次）。
    pub actions: usize,
    /// 纯文本逐字模式下会被按回车键处理（并按回车延时）的换行数量。
    pub enters: usize,
}

impl Estimate {
    pub fn rounded_seconds(&self) -> u64 {
        self.seconds.round().max(0.0) as u64
    }

    pub fn duration_text(&self) -> String {
        format_duration(self.rounded_seconds())
    }
}

/// 每个动作耗时的公共分母（毫秒）。`Text` 按字符数 × 字符间隔；`Key` 中回车走 enter_delay。
fn step_delay_ms(step: &Step, char_delay_ms: u32, enter_delay_ms: u32) -> u64 {
    match step {
        Step::Text(t) => t.chars().count() as u64 * char_delay_ms as u64,
        Step::Key { vk, repeat, .. } => {
            let per = if *vk == VK_RETURN {
                enter_delay_ms
            } else {
                char_delay_ms
            };
            *repeat as u64 * per as u64
        }
        Step::Wait { ms } => *ms as u64,
    }
}

/// 整段纯文本（解析关）的估算：换行走回车延时，其余走字符延时。
pub fn estimate_text(text: &str, settings: &TypingSettings) -> Estimate {
    let normalized = normalized_text(text);
    let chars = normalized.chars().count();
    if chars == 0 {
        return Estimate {
            seconds: 0.0,
            actions: 0,
            enters: 0,
        };
    }
    let enters_per_round = normalized.matches('\n').count();
    let repeat = settings.repeat.max(1) as usize;
    let separators = if normalized.ends_with('\n') || repeat <= 1 {
        0
    } else {
        repeat - 1
    };
    let enters = enters_per_round * repeat + separators;
    let others = chars.saturating_sub(enters_per_round) * repeat;
    let ms = enters as u64 * settings.enter_delay_ms as u64
        + others as u64 * settings.char_delay_ms as u64;
    Estimate {
        seconds: ms as f64 / 1000.0,
        actions: crate::model::count_strokes(&normalized, settings.repeat),
        enters,
    }
}

/// 已解析动作程序（单轮）的估算：按轮次累加并计入分隔回车。
pub fn estimate_program(
    steps: &[Step],
    settings: &TypingSettings,
    ends_with_newline: bool,
) -> Estimate {
    let per_round_actions: usize = steps.iter().map(Step::action_count).sum();
    if per_round_actions == 0 {
        return Estimate {
            seconds: 0.0,
            actions: 0,
            enters: 0,
        };
    }
    let repeat = settings.repeat.max(1);
    let per_round_ms: u64 = steps
        .iter()
        .map(|s| step_delay_ms(s, settings.char_delay_ms, settings.enter_delay_ms))
        .sum();
    let separators = if ends_with_newline || repeat <= 1 {
        0
    } else {
        repeat - 1
    };
    let enters_per_round: usize = steps
        .iter()
        .map(|s| match s {
            Step::Key { vk, repeat, .. } if *vk == VK_RETURN => *repeat as usize,
            _ => 0,
        })
        .sum();
    let total_ms =
        per_round_ms * repeat as u64 + separators as u64 * settings.enter_delay_ms as u64;
    Estimate {
        seconds: total_ms as f64 / 1000.0,
        actions: per_round_actions * repeat as usize + separators as usize,
        enters: enters_per_round * repeat as usize + separators as usize,
    }
}

/// 按当前设置给出一句话统计（真实字节用于界面显示）。
pub fn summary_line(text: &str, settings: &TypingSettings) -> Result<(String, Estimate), String> {
    if settings.is_line_mode() {
        let program = crate::model::build_line_program(text, &settings.line.to_options())?;
        let estimate = estimate_program(&program.steps, settings, false);
        let line = format!(
            "共 {} 行 · 预计 {} · {} 个动作",
            program.line_count,
            estimate.duration_text(),
            estimate.actions
        );
        return Ok((line, estimate));
    }
    if settings.parse_keys {
        let parsed = crate::script::parse_script(text);
        let estimate = estimate_program(&parsed.steps, settings, false);
        let line = format!(
            "共 {} 个动作 · 预计 {}",
            estimate.actions,
            estimate.duration_text()
        );
        return Ok((line, estimate));
    }
    let estimate = estimate_text(text, settings);
    let line = format!(
        "共 {} 字 · 预计 {}",
        normalized_text(text).chars().count(),
        estimate.duration_text()
    );
    Ok((line, estimate))
}

/// 预览窗口的数据：实际将执行的动作（截断）与告警（截断）。
#[derive(Clone, Debug, PartialEq)]
pub struct PreviewData {
    pub lines: Vec<String>,
    pub shown_actions: usize,
    pub total_actions: usize,
    pub warnings: Vec<String>,
    pub shown_warnings: usize,
    pub total_warnings: usize,
    pub estimate: Estimate,
    pub note: String,
}

/// 构造预览：先按 `round_program` 拿到单轮动作，再展开前 300 个动作（计入轮次）。
pub fn build_preview(text: &str, settings: &TypingSettings) -> Result<PreviewData, String> {
    let program = crate::settings::round_program(text, settings).map_err(|e| e.to_string())?;
    let line_count = if settings.is_line_mode() {
        Some(
            crate::model::build_line_program(text, &settings.line.to_options())
                .map_err(|e| e.to_string())?
                .line_count,
        )
    } else {
        None
    };
    let ends_with_newline = !settings.is_line_mode() && normalized_text(text).ends_with('\n');
    let estimate = estimate_program(&program, settings, ends_with_newline);
    let warnings: Vec<String> = if settings.is_line_mode() {
        let parsed = crate::model::build_line_program(text, &settings.line.to_options())
            .map_err(|e| e.to_string())?;
        parsed
            .warnings
            .iter()
            .map(|w| format_line_warning(w.line, &w.warning))
            .collect()
    } else if settings.parse_keys {
        crate::script::parse_script(text)
            .warnings
            .iter()
            .map(format_warning)
            .collect()
    } else {
        Vec::new()
    };

    let mut lines: Vec<String> = Vec::new();
    let repeat = settings.repeat.max(1);
    let steps_empty = program.is_empty();
    let mut total_shown = 0usize;
    let mut overall = 0usize;
    if !steps_empty {
        // 展开前 300 个动作；文本按字符拆分；轮次间按 iter_repeated 的语义补分隔回车。
        'rounds: for round in 0..repeat {
            if round > 0 && !ends_with_newline {
                overall += 1;
                if lines.len() < PREVIEW_MAX_ACTIONS {
                    lines.push(describe_step(&Step::Key {
                        vk: VK_RETURN,
                        mods: crate::model::Modifiers::new(),
                        repeat: 1,
                    }));
                    total_shown += 1;
                } else {
                    break 'rounds;
                }
            }
            for step in &program {
                match step {
                    Step::Text(t) => {
                        for ch in t.chars() {
                            overall += 1;
                            if lines.len() < PREVIEW_MAX_ACTIONS {
                                lines.push(format!("文本 {:?}", ch.to_string()));
                                total_shown += 1;
                            } else {
                                break 'rounds;
                            }
                        }
                    }
                    Step::Key {
                        vk,
                        mods,
                        repeat: r,
                    } => {
                        for _ in 0..(*r).max(1) {
                            overall += 1;
                            if lines.len() < PREVIEW_MAX_ACTIONS {
                                lines.push(format_key(*vk, mods.vks(), 1));
                                total_shown += 1;
                            } else {
                                break 'rounds;
                            }
                        }
                    }
                    Step::Wait { ms } => {
                        overall += 1;
                        if lines.len() < PREVIEW_MAX_ACTIONS {
                            lines.push(format!("等待 {ms} ms"));
                            total_shown += 1;
                        } else {
                            break 'rounds;
                        }
                    }
                }
            }
        }
    }

    let total_warnings = warnings.len();
    let shown_warnings = warnings.len().min(PREVIEW_MAX_WARNINGS);
    let note = if settings.is_line_mode() {
        let action = crate::settings::line_action_label(&settings.line.per_line_action);
        let label = if action == "无" {
            "无".to_string()
        } else {
            action
        };
        format!(
            "逐行模式 · 行尾动作：{label} · 共 {} 行",
            line_count.unwrap_or(0)
        )
    } else if settings.parse_keys {
        "整段模式 · 解析按键标记".to_string()
    } else {
        PREVIEW_PARSE_OFF_NOTE.to_string()
    };

    Ok(PreviewData {
        lines,
        shown_actions: total_shown,
        total_actions: overall.max(estimate.actions),
        warnings: warnings.into_iter().take(PREVIEW_MAX_WARNINGS).collect(),
        shown_warnings,
        total_warnings,
        estimate,
        note,
    })
}

/// 时长文本：任何量级都保留到秒。
/// 0 秒、59 秒、1 分 5 秒、1 小时 2 分 3 秒。
pub fn format_duration(seconds: u64) -> String {
    if seconds < 60 {
        return format!("{seconds} 秒");
    }
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours} 小时 {minutes} 分 {secs} 秒")
    } else {
        format!("{minutes} 分 {secs} 秒")
    }
}

/// 剩余时间的口语化文本（≤60 秒只说秒数）。
pub fn format_remaining(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    if s < 60 {
        format!("{s} 秒")
    } else {
        format_duration(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Modifiers, key_step};

    #[test]
    fn duration_keeps_seconds_at_every_scale() {
        assert_eq!(format_duration(0), "0 秒");
        assert_eq!(format_duration(59), "59 秒");
        assert_eq!(format_duration(60), "1 分 0 秒");
        assert_eq!(format_duration(65), "1 分 5 秒");
        assert_eq!(format_duration(3600), "1 小时 0 分 0 秒");
        assert_eq!(format_duration(3723), "1 小时 2 分 3 秒");
        assert_eq!(format_duration(90065), "25 小时 1 分 5 秒");
    }

    #[test]
    fn describe_and_key_format() {
        assert_eq!(format_key(VK_RETURN, &[], 1), "按键 ENTER");
        assert_eq!(
            format_key(0x41, &[VK_CONTROL, VK_SHIFT], 3),
            "按键 CTRL+SHIFT+A ×3"
        );
        assert_eq!(describe_step(&Step::Wait { ms: 500 }), "等待 500 ms");
    }

    #[test]
    fn text_estimate_counts_newlines_as_enter() {
        let s = TypingSettings::default();
        let e = estimate_text("ab\nc", &s);
        assert_eq!(e.actions, 4);
        assert_eq!(e.enters, 1);
        assert!((e.seconds - 0.3).abs() < 1e-9);
    }

    #[test]
    fn text_estimate_repeat_without_trailing_newline_adds_separator() {
        let s = TypingSettings {
            repeat: 3,
            ..TypingSettings::default()
        };
        let e = estimate_text("ab", &s);
        assert_eq!(e.actions, 8); // 3*2 + 2
        assert_eq!(e.enters, 2);
        assert!((e.seconds - (0.05 * 6.0 + 0.15 * 2.0)).abs() < 1e-9);
    }

    #[test]
    fn parse_off_preview_is_literal_not_markers() {
        let s = TypingSettings::default();
        let text = "{TAB}";
        let preview = build_preview(text, &s).unwrap();
        assert!(preview.note.contains("原样"));
        assert_eq!(preview.total_actions, 5);
        assert_eq!(preview.lines.len(), 5);
        assert!(preview.lines.iter().all(|l| l.starts_with("文本 ")));
    }

    #[test]
    fn parse_on_preview_uses_parsed_program() {
        let s = TypingSettings {
            parse_keys: true,
            ..TypingSettings::default()
        };
        let preview = build_preview("{TAB}a", &s).unwrap();
        assert_eq!(preview.total_actions, 2);
        assert_eq!(preview.lines[0], "按键 TAB");
        assert!(preview.lines[1].contains("文本"));
    }

    #[test]
    fn preview_truncates_at_300_actions() {
        let s = TypingSettings {
            parse_keys: true,
            ..TypingSettings::default()
        };
        let text = "a".repeat(1000);
        let preview = build_preview(&text, &s).unwrap();
        assert_eq!(preview.lines.len(), PREVIEW_MAX_ACTIONS);
        assert_eq!(preview.total_actions, 1000);
    }

    #[test]
    fn line_preview_includes_line_action_and_wait() {
        let s = TypingSettings {
            mode: crate::settings::MODE_LINE.to_string(),
            line: crate::settings::LineSettings::from_strings("enter", "500", false, true, true),
            ..TypingSettings::default()
        };
        let preview = build_preview("a\n\nb", &s).unwrap();
        // act_on_last=false → 只有第一行带行尾动作：a ENTER WAIT500 b
        assert_eq!(preview.total_actions, 4);
        assert!(preview.lines[0].starts_with("文本"));
        assert_eq!(preview.lines[1], "按键 ENTER");
        assert_eq!(preview.lines[2], "等待 500 ms");
        assert!(preview.note.contains("逐行"));
    }

    #[test]
    fn preview_matches_prepared_job_counts() {
        let s = TypingSettings::default();
        let text = "hello\nworld";
        let prepared = crate::settings::prepare_job(text, &s, true).unwrap();
        let preview = build_preview(text, &s).unwrap();
        assert_eq!(prepared.total_actions, preview.total_actions);
        assert_eq!(prepared.total_actions, 11);
        let actual = crate::model::build_program(text, 1, false);
        assert_eq!(actual.len(), preview.lines.len());
        for (step, line) in actual.iter().zip(preview.lines.iter()) {
            assert_eq!(describe_step(step), *line);
        }
    }

    #[test]
    fn summary_line_modes() {
        let s = TypingSettings::default();
        let (line, _) = summary_line("abc", &s).unwrap();
        assert!(line.starts_with("共 3 字"));
        let s = TypingSettings {
            parse_keys: true,
            ..TypingSettings::default()
        };
        let (line, _) = summary_line("{TAB}", &s).unwrap();
        assert!(line.contains("个动作"));
        let s = TypingSettings {
            mode: crate::settings::MODE_LINE.to_string(),
            ..TypingSettings::default()
        };
        let (line, _) = summary_line("a\nb", &s).unwrap();
        assert!(line.starts_with("共 2 行"));
    }

    #[test]
    fn format_warning_has_position() {
        let w = ParseWarning {
            position: 2,
            token: "{XX}".into(),
            message: "未知按键标记".into(),
        };
        assert!(format_warning(&w).contains("第 3 字符"));
        assert!(format_line_warning(4, &w).contains("第 4 行第 3 字符"));
    }

    #[test]
    fn estimate_program_matches_expanded_sum() {
        let steps = vec![
            crate::model::text_step("ab"),
            key_step(VK_RETURN, Modifiers::new(), 1),
            Step::Wait { ms: 1000 },
        ];
        let s = TypingSettings {
            repeat: 2,
            ..TypingSettings::default()
        };
        let e = estimate_program(&steps, &s, false);
        // 每轮: 2*50 + 150 + 1000 = 1250；两轮 + 分隔回车 150 = 2650ms
        assert!((e.seconds - 2.65).abs() < 1e-9);
        assert_eq!(e.actions, 9); // 每轮 4 个动作 ×2 轮 + 1 个分隔回车
    }
}
