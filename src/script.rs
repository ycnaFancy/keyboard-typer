//! 按键标记解析：把 `{TAB}` / `{CTRL+A}` / `{TAB 3}` / `{WAIT 500}` 变成 [`Step`]。
//!
//! 纯函数，不发送任何按键。设计原则：**无法识别的东西一律按字面量保留，并记一条带位置的 warning**。

use crate::constants::*;
use crate::keymap;
use crate::model::{Modifiers, Step, key_step, text_step, wait_step};

/// `{KEY n}` 的重复次数区间。
pub const REPEAT_RANGE: (i64, i64) = (1, 100);
/// `{WAIT n}` 的毫秒数区间。
pub const WAIT_RANGE_MS: (i64, i64) = (0, 60_000);
const MAX_COUNT_DIGITS: usize = 9;
const TOKEN_PREVIEW_CHARS: usize = 40;

/// 中文别名 → keymap 标准键名（只在解析层生效）。
pub const CHINESE_ALIASES: &[(&str, &str)] = &[
    ("回车", "ENTER"),
    ("制表", "TAB"),
    ("退格", "BACKSPACE"),
    ("删除", "DELETE"),
    ("上", "UP"),
    ("下", "DOWN"),
    ("左", "LEFT"),
    ("右", "RIGHT"),
    ("空格", "SPACE"),
];

pub fn is_modifier(vk: u16) -> bool {
    VK_MODIFIER_ORDER.contains(&vk)
}

/// 先查中文别名，再交给 keymap（大小写、空格、下划线、连字符都不敏感）。
pub fn resolve_with_chinese_alias(name: &str) -> Option<u16> {
    let joined: String = name.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some((_, alias)) = CHINESE_ALIASES.iter().find(|(k, _)| *k == joined) {
        return keymap::resolve(alias);
    }
    keymap::resolve(name)
}

/// 一条解析告警。`position` 是原始文本里的字符下标（0 基，`{` 所在位置）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseWarning {
    pub position: usize,
    pub token: String,
    pub message: String,
}

/// 解析结果：程序与告警。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParseResult {
    pub steps: Vec<Step>,
    pub warnings: Vec<ParseWarning>,
}

impl ParseResult {
    /// 总动作数（`wait` 也算一个）。
    pub fn action_count(&self) -> usize {
        self.steps.iter().map(Step::action_count).sum()
    }
    /// 逐字输入的字符数，不含回车与按键动作。
    pub fn char_count(&self) -> usize {
        self.steps
            .iter()
            .filter_map(|s| match s {
                Step::Text(t) => Some(t.chars().count()),
                _ => None,
            })
            .sum()
    }
    pub fn has_actions(&self) -> bool {
        self.action_count() > 0
    }
}

struct InvalidToken(String);

impl From<InvalidToken> for String {
    fn from(v: InvalidToken) -> Self {
        v.0
    }
}

type ParseTokenResult = Result<Step, InvalidToken>;

fn invalid(msg: impl Into<String>) -> InvalidToken {
    InvalidToken(msg.into())
}

/// 解析带按键标记的正文。连续普通文本合并成一个 `Text` Step。
pub fn parse_script(text: &str) -> ParseResult {
    let chars: Vec<char> = text.chars().collect();
    let mut steps: Vec<Step> = Vec::new();
    let mut warnings: Vec<ParseWarning> = Vec::new();
    let mut buffer = String::new();

    fn flush(steps: &mut Vec<Step>, buffer: &mut String) {
        if !buffer.is_empty() {
            steps.push(text_step(std::mem::take(buffer)));
        }
    }

    let len = chars.len();
    let mut index = 0usize;
    while index < len {
        let ch = chars[index];
        if ch == '\r' || ch == '\n' {
            flush(&mut steps, &mut buffer);
            steps.push(key_step(VK_RETURN, Modifiers::new(), 1));
            if ch == '\r' && chars.get(index + 1) == Some(&'\n') {
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        if ch == '{' {
            if chars.get(index + 1) == Some(&'{') {
                buffer.push('{');
                index += 2;
                continue;
            }
            match find_closing(&chars, index) {
                None => {
                    warnings.push(ParseWarning {
                        position: index,
                        token: "{".into(),
                        message: "「{」没有对应的「}」，已按原样输入".into(),
                    });
                    buffer.push('{');
                    index += 1;
                }
                Some(closing) => {
                    let raw: String = chars[index..=closing].iter().collect();
                    let content: String = chars[index + 1..closing].iter().collect();
                    if content.contains('{') {
                        warnings.push(ParseWarning {
                            position: index,
                            token: preview(&raw),
                            message: "标记里不能再嵌「{」，已按原样输入".into(),
                        });
                        buffer.push_str(&raw);
                        index = closing + 1;
                        continue;
                    }
                    match parse_token(&content) {
                        Err(InvalidToken(msg)) => {
                            warnings.push(ParseWarning {
                                position: index,
                                token: preview(&raw),
                                message: format!("{msg}，已按原样输入"),
                            });
                            buffer.push_str(&raw);
                        }
                        Ok(step) => {
                            flush(&mut steps, &mut buffer);
                            steps.push(step);
                        }
                    }
                    index = closing + 1;
                }
            }
            continue;
        }
        if ch == '}' {
            buffer.push('}');
            if chars.get(index + 1) == Some(&'}') {
                index += 2;
            } else {
                index += 1;
            }
            continue;
        }
        buffer.push(ch);
        index += 1;
    }
    flush(&mut steps, &mut buffer);
    ParseResult { steps, warnings }
}

/// 数一数正文里有多少个「能解析成按键或等待」的标记（`{{` 转义与无效标记不计）。
pub fn count_markers(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut count = 0usize;
    let mut index = 0usize;
    while index < len {
        if chars[index] == '{' && chars.get(index + 1) == Some(&'{') {
            index += 2;
            continue;
        }
        if chars[index] != '{' {
            index += 1;
            continue;
        }
        match find_closing(&chars, index) {
            None => {
                index += 1;
                continue;
            }
            Some(closing) => {
                let content: String = chars[index + 1..closing].iter().collect();
                if !content.contains('{') && parse_token(&content).is_ok() {
                    count += 1;
                }
                index = closing + 1;
            }
        }
    }
    count
}

/// 从 `start` 处的 `{` 找配对的 `}`；按深度计数，找不到返回 `None`。
fn find_closing(chars: &[char], start: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, &c) in chars.iter().enumerate().skip(start) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn preview(raw: &str) -> String {
    let count = raw.chars().count();
    if count <= TOKEN_PREVIEW_CHARS {
        return raw.to_string();
    }
    let mut s: String = raw.chars().take(TOKEN_PREVIEW_CHARS).collect();
    s.push('…');
    s
}

/// 严格十进制整数：可选正负号 + ASCII 数字；最多 9 位；不接受下划线/上标/小数。
fn parse_count(raw: &str) -> Result<i64, InvalidToken> {
    if raw.chars().count() > MAX_COUNT_DIGITS {
        return Err(invalid("次数超出范围"));
    }
    let (neg, body) = if let Some(b) = raw.strip_prefix('-') {
        (true, b)
    } else if let Some(b) = raw.strip_prefix('+') {
        (false, b)
    } else {
        (false, raw)
    };
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("次数必须是整数"));
    }
    let mut value: i64 = 0;
    for b in body.bytes() {
        value = value * 10 + (b - b'0') as i64;
    }
    Ok(if neg { -value } else { value })
}

fn parse_token(content: &str) -> ParseTokenResult {
    let parts: Vec<&str> = content.split_whitespace().collect();
    if parts.is_empty() {
        return Err(invalid("空标记"));
    }
    if parts.len() > 2 {
        return Err(invalid("标记格式无法识别"));
    }
    let name = parts[0];
    let mut count: i64 = 1;
    if parts.len() == 2 {
        count = parse_count(parts[1])?;
    }
    if name.to_uppercase() == "WAIT" {
        if parts.len() != 2 {
            return Err(invalid("WAIT 缺少毫秒数"));
        }
        let (low, high) = WAIT_RANGE_MS;
        if !(low..=high).contains(&count) {
            return Err(invalid(format!("等待时间需在 {low}–{high} 毫秒之间")));
        }
        return Ok(wait_step(count as u32));
    }
    let (low, high) = REPEAT_RANGE;
    if !(low..=high).contains(&count) {
        return Err(invalid(format!("重复次数需在 {low}–{high} 之间")));
    }
    let (vk, mods) = parse_key(name)?;
    Ok(key_step(vk, mods, count as u16))
}

fn parse_key(name: &str) -> Result<(u16, Modifiers), InvalidToken> {
    let parts: Vec<&str> = name.split('+').collect();
    if parts.len() == 1 {
        return match resolve_with_chinese_alias(parts[0]) {
            Some(vk) => Ok((vk, Modifiers::new())),
            None => Err(invalid(format!("未知按键「{}」", parts[0]))),
        };
    }
    let last = parts[parts.len() - 1];
    if last.is_empty() {
        return Err(invalid("组合键缺少主键"));
    }
    let mut mods: Vec<u16> = Vec::new();
    for part in &parts[..parts.len() - 1] {
        let Some(m) = keymap::resolve(part) else {
            return Err(invalid(format!("未知修饰键「{part}」")));
        };
        if !is_modifier(m) {
            return Err(invalid(format!("未知修饰键「{part}」")));
        }
        mods.push(m);
    }
    let Some(key) = resolve_with_chinese_alias(last) else {
        return Err(invalid(format!("未知按键「{last}」")));
    };
    Ok((key, Modifiers::from_vks(&mods)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_enter() {
        let r = parse_script("hello\r\nworld\n");
        assert!(r.warnings.is_empty());
        assert_eq!(
            r.steps,
            vec![
                text_step("hello"),
                key_step(VK_RETURN, Modifiers::new(), 1),
                text_step("world"),
                key_step(VK_RETURN, Modifiers::new(), 1),
            ]
        );
        assert_eq!(r.char_count(), 10);
        assert_eq!(r.action_count(), 12);
    }

    #[test]
    fn tab_and_combo_and_repeat() {
        let r = parse_script("{TAB}a{CTRL+A}{TAB 3}{SHIFT+CTRL+X}");
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.steps[0], key_step(0x09, Modifiers::new(), 1));
        assert_eq!(r.steps[1], text_step("a"));
        assert_eq!(r.steps[2], key_step(0x41, Modifiers::ctrl(), 1));
        assert_eq!(r.steps[3], key_step(0x09, Modifiers::new(), 3));
        if let Step::Key { vk, mods, .. } = &r.steps[4] {
            assert_eq!(*vk, 0x58);
            assert_eq!(mods.vks(), &[VK_CONTROL, VK_SHIFT]);
        } else {
            panic!()
        }
    }

    #[test]
    fn wait_and_zero_wait() {
        let r = parse_script("a{WAIT 500}b{WAIT 0}");
        assert!(r.warnings.is_empty());
        assert_eq!(r.steps[1], wait_step(500));
        assert_eq!(*r.steps.last().unwrap(), wait_step(0));
        assert_eq!(r.action_count(), 4);
    }

    #[test]
    fn escapes_and_nesting() {
        let r = parse_script("{{TAB}}");
        assert!(r.warnings.is_empty());
        assert_eq!(r.steps, vec![text_step("{TAB}")]);
        let r = parse_script("{{{TAB}}}");
        // "{{" -> literal '{', then {TAB} marker, then '}' literal
        assert_eq!(
            r.steps,
            vec![
                text_step("{"),
                key_step(0x09, Modifiers::new(), 1),
                text_step("}")
            ]
        );
        assert!(r.warnings.is_empty());
    }

    #[test]
    fn invalid_tokens_are_literal_with_warning() {
        let cases = [
            ("{NOPE}", "未知按键「NOPE」"),
            ("{TAB 0}", "重复次数需在 1–100 之间"),
            ("{TAB 101}", "重复次数需在 1–100 之间"),
            ("{WAIT}", "WAIT 缺少毫秒数"),
            ("{WAIT 60001}", "等待时间需在 0–60000 毫秒之间"),
            ("{TAB -1}", "重复次数需在 1–100 之间"),
            ("{TAB abc}", "次数必须是整数"),
            ("{TAB 2}", ""),
        ];
        for (raw, msg) in cases {
            let r = parse_script(raw);
            if msg.is_empty() {
                assert!(r.warnings.is_empty(), "{raw}");
                continue;
            }
            assert_eq!(r.warnings.len(), 1, "{raw}: {:?}", r.warnings);
            assert!(
                r.warnings[0].message.contains(msg),
                "{raw}: {}",
                r.warnings[0].message
            );
            assert!(r.warnings[0].message.ends_with("，已按原样输入"));
            assert_eq!(r.steps, vec![text_step(raw)]);
            assert_eq!(r.warnings[0].position, 0);
        }
    }

    #[test]
    fn unclosed_and_nested_brace() {
        let r = parse_script("x{TAB");
        assert_eq!(r.steps, vec![text_step("x{TAB")]);
        assert_eq!(r.warnings[0].position, 1);
        assert_eq!(r.warnings[0].token, "{");
        assert!(r.warnings[0].message.contains("没有对应的「}」"));

        let r = parse_script("{TAB{ENTER}}");
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].message.contains("标记里不能再嵌「{」"));
        assert_eq!(r.steps, vec![text_step("{TAB{ENTER}}")]);
    }

    #[test]
    fn position_is_char_index_not_byte() {
        let r = parse_script("中文{XX}");
        assert_eq!(r.warnings[0].position, 2);
        assert_eq!(r.steps, vec![text_step("中文{XX}")]);
    }

    #[test]
    fn long_token_preview_truncated() {
        let raw = format!("{{{}×3}}", "a".repeat(60));
        let r = parse_script(&raw);
        assert_eq!(r.warnings[0].token.chars().count(), 41);
        assert!(r.warnings[0].token.ends_with('…'));
        // 未闭合的「{」按原文保留，token 就是一个 "{"
        let r = parse_script("{TAB");
        assert_eq!(r.warnings[0].token, "{");
    }

    #[test]
    fn chinese_aliases_and_modifiers() {
        let r = parse_script("{CTRL+回车}{上}{空格 2}{shift+制表}");
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(r.steps[0], key_step(VK_RETURN, Modifiers::ctrl(), 1));
        assert_eq!(r.steps[1], key_step(0x26, Modifiers::new(), 1));
        assert_eq!(r.steps[2], key_step(0x20, Modifiers::new(), 2));
        assert_eq!(r.steps[3], key_step(VK_TAB, Modifiers::shift(), 1));
    }

    #[test]
    fn bad_modifier_and_missing_main() {
        for raw in ["{TAB+A}", "{CTRL+}", "{FOO+A}"] {
            let r = parse_script(raw);
            assert_eq!(r.warnings.len(), 1, "{raw}");
            assert_eq!(r.steps, vec![text_step(raw)]);
        }
    }

    #[test]
    fn huge_and_unicode_digits_degrade() {
        let r = parse_script("{TAB 99999999999}");
        assert_eq!(r.warnings.len(), 1);
        let r = parse_script("{TAB ²}");
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].message.contains("次数必须是整数"));
        let r = parse_script("{TAB 1_0}");
        assert_eq!(r.warnings.len(), 1);
    }

    #[test]
    fn count_markers_matches_effectiveness() {
        assert_eq!(count_markers("no markers {json: true} {TAB}"), 1);
        assert_eq!(
            count_markers("{{TAB}} {TAB 3} {WAIT 10} {NOPE} {TAB 300}"),
            2
        );
        assert_eq!(count_markers("{{{{"), 0);
    }

    #[test]
    fn nested_outer_consumes_inner_as_literal() {
        let r = parse_script("{A{B}}");
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(r.steps, vec![text_step("{A{B}}")]);
    }
}
