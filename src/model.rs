//! 录入任务的数据模型：击键、Step 程序与逐行展开。
//!
//! 纯逻辑：不依赖 egui / windows，可在任意平台单独编译测试。

use std::borrow::Cow;

use crate::constants::*;
use crate::keymap;

/// 修饰键集合：按 `VK_MODIFIER_ORDER`（Ctrl → Alt → Shift → Win）排好，未知键保持追加顺序。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Modifiers(pub Vec<u16>);

impl Modifiers {
    pub fn new() -> Self {
        Self(Vec::new())
    }
    /// 从任意顺序的虚拟键码构建，去重并按固定顺序排列。
    pub fn from_vks(vks: &[u16]) -> Self {
        let mut out: Vec<u16> = Vec::new();
        for &vk in VK_MODIFIER_ORDER.iter() {
            if vks.contains(&vk) {
                out.push(vk);
            }
        }
        for &vk in vks {
            if !VK_MODIFIER_ORDER.contains(&vk) && !out.contains(&vk) {
                out.push(vk);
            }
        }
        Self(out)
    }
    pub fn ctrl() -> Self {
        Self(vec![VK_CONTROL])
    }
    pub fn alt() -> Self {
        Self(vec![VK_MENU])
    }
    pub fn shift() -> Self {
        Self(vec![VK_SHIFT])
    }
    pub fn win() -> Self {
        Self(vec![VK_LWIN])
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn contains(&self, vk: u16) -> bool {
        self.0.contains(&vk)
    }
    pub fn vks(&self) -> &[u16] {
        &self.0
    }
}

/// 程序里的一步动作。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    /// 一段文本；引擎逐字符发送。
    Text(String),
    /// 一个按键：主键 + 修饰键 + 重复次数。
    Key {
        vk: u16,
        mods: Modifiers,
        repeat: u16,
    },
    /// 纯等待（毫秒），不产生按键，占一个动作。
    Wait { ms: u32 },
}

impl Step {
    /// 这一步算多少个「动作」：文本按字符数，按键按重复次数，等待算 1。
    pub fn action_count(&self) -> usize {
        match self {
            Step::Text(s) => s.chars().count(),
            Step::Key { repeat, .. } => *repeat as usize,
            Step::Wait { .. } => 1,
        }
    }
    pub fn is_wait(&self) -> bool {
        matches!(self, Step::Wait { .. })
    }
    pub fn is_enter(&self) -> bool {
        matches!(self, Step::Key { vk, .. } if *vk == VK_RETURN)
    }
}

pub fn text_step(text: impl Into<String>) -> Step {
    Step::Text(text.into())
}

pub fn key_step(vk: u16, mods: Modifiers, repeat: u16) -> Step {
    Step::Key {
        vk,
        mods,
        repeat: repeat.max(1),
    }
}

pub fn wait_step(ms: u32) -> Step {
    Step::Wait { ms }
}

/// 一次录入任务的全部参数（时间单位：毫秒）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypingJob {
    pub text: String,
    pub char_delay_ms: u32,
    pub enter_delay_ms: u32,
    pub repeat: u32,
    pub countdown_s: u32,
    pub bypass_ime: bool,
    pub lock_target: bool,
}

impl Default for TypingJob {
    fn default() -> Self {
        Self {
            text: String::new(),
            char_delay_ms: DEFAULT_CHAR_DELAY_MS,
            enter_delay_ms: DEFAULT_ENTER_DELAY_MS,
            repeat: DEFAULT_REPEAT,
            countdown_s: DEFAULT_COUNTDOWN_SECONDS,
            bypass_ime: true,
            lock_target: true,
        }
    }
}

impl TypingJob {
    /// 构建默认任务（测试/示例用）。
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

// ---------------------------------------------------------------- 逐行模式

pub const LINE_ACTION_NONE: &str = "none";

/// 逐行模式的解析提示：原始行号（1 基）+ 该行内的 warning。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineWarning {
    pub line: usize,
    pub warning: crate::script::ParseWarning,
}

/// 逐行模式展开出来的程序。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineProgram {
    pub steps: Vec<Step>,
    /// 每行第一个动作的 0 基下标；长度等于处理过的行数。
    pub line_starts: Vec<usize>,
    pub line_count: usize,
    pub warnings: Vec<LineWarning>,
}

impl LineProgram {
    pub fn action_count(&self) -> usize {
        count_steps(&self.steps)
    }
}

/// 逐行模式的选项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineOptions {
    pub per_line_action: String,
    pub skip_blank: bool,
    pub skip_comment: bool,
    pub line_wait_ms: u32,
    pub act_on_last: bool,
}

impl Default for LineOptions {
    fn default() -> Self {
        Self {
            per_line_action: LINE_ACTION_NONE.to_string(),
            skip_blank: true,
            skip_comment: true,
            line_wait_ms: 0,
            act_on_last: false,
        }
    }
}

/// 已解析的行尾动作：`None` 表示不追加。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineAction(pub Option<Step>);

/// 把「行尾动作」字符串解析成 Step；`none` / 空 / 「无」→ None；未知键名报错。
pub fn parse_line_action(action: &str) -> Result<Option<Step>, String> {
    let text = action.trim();
    if text.is_empty() || text.eq_ignore_ascii_case(LINE_ACTION_NONE) || text == "无" {
        return Ok(None);
    }
    let joined: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let vk = crate::script::resolve_with_chinese_alias(&joined)
        .or_else(|| keymap::resolve(text))
        .ok_or_else(|| format!("未知的逐行动作：{action:?}"))?;
    Ok(Some(key_step(vk, Modifiers::new(), 1)))
}

/// 按 Python `str.splitlines()` 语义切行：`\r\n`、`\n`、`\r` 及其它行分隔符；
/// 末尾的行分隔符不产生额外空行。
pub fn split_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            '\n' | '\u{000B}' | '\u{000C}' | '\u{001C}' | '\u{001D}' | '\u{001E}' | '\u{0085}'
            | '\u{2028}' | '\u{2029}' => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 从已切好的行（每个元素一行）构建逐行程序。
pub fn build_line_program_from_lines(
    lines: &[String],
    opts: &LineOptions,
) -> Result<LineProgram, String> {
    let action_step = parse_line_action(&opts.per_line_action)?;
    let wait_ms = opts.line_wait_ms;

    let mut kept: Vec<(usize, &str)> = Vec::new();
    for (i, body) in lines.iter().enumerate() {
        if opts.skip_blank && body.trim().is_empty() {
            continue;
        }
        if opts.skip_comment && body.trim_start().starts_with('#') {
            continue;
        }
        kept.push((i + 1, body.as_str()));
    }

    let mut steps: Vec<Step> = Vec::new();
    let mut line_starts: Vec<usize> = Vec::new();
    let mut warnings: Vec<LineWarning> = Vec::new();
    let total = kept.len();
    for (position, (number, body)) in kept.iter().enumerate() {
        line_starts.push(steps.len());
        let parsed = crate::script::parse_script(body);
        steps.extend(parsed.steps);
        warnings.extend(parsed.warnings.into_iter().map(|w| LineWarning {
            line: *number,
            warning: w,
        }));
        let is_last = position + 1 == total;
        if let Some(step) = &action_step
            && (opts.act_on_last || !is_last)
        {
            steps.push(step.clone());
        }
        if !is_last && wait_ms > 0 {
            steps.push(wait_step(wait_ms));
        }
    }

    Ok(LineProgram {
        steps,
        line_starts,
        line_count: total,
        warnings,
    })
}

/// 把整段文本按 `splitlines()` 切开后构建逐行程序。
pub fn build_line_program(text: &str, opts: &LineOptions) -> Result<LineProgram, String> {
    build_line_program_from_lines(&split_lines(text), opts)
}

// ---------------------------------------------------------------- 文本展开

/// 把 `\r\n` / `\r` 统一成 `\n`。
pub fn normalized_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// 纯文本展开（惰性）：逐字符一个 Step、换行→回车；轮次间仅在正文不以换行结尾时补回车。
pub struct ProgramIter<'a> {
    #[allow(dead_code)]
    normalized: String,
    repeat: u32,
    round: u32,
    src: Vec<char>,
    chars: std::vec::IntoIter<char>,
    separator: bool,
    parsed: Option<&'a [Step]>,
    ends_with_newline: bool,
    idx: usize,
}

impl<'a> ProgramIter<'a> {
    fn from_text(text: &str, repeat: u32) -> Self {
        let normalized = normalized_text(text);
        let separator = !normalized.is_empty() && !normalized.ends_with('\n');
        let src: Vec<char> = normalized.chars().collect();
        let chars = src.clone().into_iter();
        Self {
            normalized,
            repeat: repeat.max(1),
            round: 0,
            src,
            chars,
            separator,
            parsed: None,
            ends_with_newline: false,
            idx: 0,
        }
    }
    fn from_steps(steps: &'a [Step], repeat: u32, ends_with_newline: bool) -> Self {
        Self {
            normalized: String::new(),
            repeat: repeat.max(1),
            round: 0,
            src: Vec::new(),
            chars: Vec::new().into_iter(),
            separator: false,
            parsed: Some(steps),
            ends_with_newline,
            idx: 0,
        }
    }
    fn empty() -> Self {
        Self::from_steps(&[], 1, false)
    }
}

impl<'a> Iterator for ProgramIter<'a> {
    type Item = Cow<'a, Step>;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(steps) = self.parsed {
            if steps.is_empty() {
                return None;
            }
            loop {
                if self.idx < steps.len() {
                    let s = &steps[self.idx];
                    self.idx += 1;
                    return Some(Cow::Borrowed(s));
                }
                self.idx = 0;
                self.round += 1;
                if self.round >= self.repeat {
                    return None;
                }
                if !self.ends_with_newline {
                    return Some(Cow::Owned(key_step(VK_RETURN, Modifiers::new(), 1)));
                }
            }
        }
        // 文本模式
        if self.src.is_empty() || self.round >= self.repeat {
            return None;
        }
        loop {
            if let Some(c) = self.chars.next() {
                return Some(Cow::Owned(if c == '\n' {
                    key_step(VK_RETURN, Modifiers::new(), 1)
                } else {
                    Step::Text(c.to_string())
                }));
            }
            // 本轮文本耗尽
            self.round += 1;
            if self.round >= self.repeat {
                return None;
            }
            self.chars = self.src.clone().into_iter();
            if self.separator {
                return Some(Cow::Owned(key_step(VK_RETURN, Modifiers::new(), 1)));
            }
        }
    }
}

/// 惰性产出纯文本程序。
pub fn iter_program(text: &str, repeat: u32) -> ProgramIter<'static> {
    ProgramIter::from_text(text, repeat)
}

/// 惰性展开已解析的单轮程序（轮次间按需补分隔回车）。
pub fn iter_repeated<'a>(
    steps: &'a [Step],
    repeat: u32,
    ends_with_newline: bool,
) -> ProgramIter<'a> {
    if steps.is_empty() {
        return ProgramIter::empty();
    }
    ProgramIter::from_steps(steps, repeat, ends_with_newline)
}

/// 统计程序动作数（`wait` 也算 1）。
pub fn count_steps(steps: &[Step]) -> usize {
    steps.iter().map(Step::action_count).sum()
}

/// 统计 `iter_repeated` 会产出的动作数，不展开轮次。
pub fn count_repeated(steps: &[Step], repeat: u32, ends_with_newline: bool) -> usize {
    let per_round = count_steps(steps);
    if per_round == 0 {
        return 0;
    }
    let repeat = repeat.max(1) as usize;
    let separators = if ends_with_newline || repeat <= 1 {
        0
    } else {
        repeat - 1
    };
    per_round.saturating_mul(repeat).saturating_add(separators)
}

/// 统计纯文本程序的动作数（不展开）。
pub fn count_strokes(text: &str, repeat: u32) -> usize {
    let normalized = normalized_text(text);
    let length = normalized.chars().count();
    if length == 0 {
        return 0;
    }
    let repeat = repeat.max(1) as usize;
    let separators = if normalized.ends_with('\n') || repeat <= 1 {
        0
    } else {
        repeat - 1
    };
    length.saturating_mul(repeat).saturating_add(separators)
}

/// 把正文展开成 Step 列表（测试、预览与小型任务用）。
pub fn build_program(text: &str, repeat: u32, parse_keys: bool) -> Vec<Step> {
    if !parse_keys {
        return iter_program(text, repeat).map(Cow::into_owned).collect();
    }
    let parsed = crate::script::parse_script(text);
    let ends = normalized_text(text).ends_with('\n');
    iter_repeated(&parsed.steps, repeat, ends)
        .map(Cow::into_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_crlf() {
        assert_eq!(normalized_text("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalized_text("\r\n\r"), "\n\n");
    }

    #[test]
    fn text_program_and_count_agree() {
        for (text, repeat) in [("abc", 3), ("abc\n", 3), ("\n", 2), ("", 5), ("a\n\nb", 2)] {
            let v: Vec<Step> = iter_program(text, repeat).map(Cow::into_owned).collect();
            assert_eq!(v.len(), count_strokes(text, repeat), "text={text:?}");
        }
    }

    #[test]
    fn separators_between_rounds() {
        let v = build_program("ab", 3, false);
        // a b ENTER a b ENTER a b
        assert_eq!(v.len(), 8);
        assert!(v[2].is_enter());
        assert!(v[5].is_enter());
        let v = build_program("ab\n", 3, false);
        assert_eq!(v.len(), 9); // a b ENTER a b ENTER a b ENTER
        assert!(
            v.iter()
                .all(|s| !(s.is_enter() && v.iter().filter(|x| x.is_enter()).count() == 4))
        );
        assert_eq!(v.len(), 9);
    }

    #[test]
    fn empty_text_has_no_steps() {
        assert_eq!(count_strokes("", 9), 0);
        assert_eq!(iter_program("", 9).count(), 0);
    }

    #[test]
    fn repeat_below_one_treated_as_one() {
        assert_eq!(count_strokes("ab", 0), 2);
        assert_eq!(build_program("ab", 0, false).len(), 2);
    }

    #[test]
    fn repeated_steps_count_matches() {
        let steps = vec![
            text_step("hi"),
            key_step(VK_TAB, Modifiers::new(), 2),
            wait_step(100),
        ];
        for repeat in 0..4 {
            for ends in [false, true] {
                let v: Vec<Step> = iter_repeated(&steps, repeat, ends)
                    .map(Cow::into_owned)
                    .collect();
                let actions: usize = v.iter().map(|s| s.action_count()).sum();
                assert_eq!(actions, count_repeated(&steps, repeat, ends));
            }
        }
    }

    #[test]
    fn modifiers_are_ordered() {
        let m = Modifiers::from_vks(&[VK_LWIN, VK_SHIFT, VK_CONTROL]);
        assert_eq!(m.vks(), &[VK_CONTROL, VK_SHIFT, VK_LWIN]);
        assert!(Modifiers::from_vks(&[VK_SHIFT, VK_CONTROL]).vks() == [VK_CONTROL, VK_SHIFT]);
    }

    #[test]
    fn line_program_basic_rules() {
        let text = "# comment\n\nhello\n{TAB}world\nend\n";
        let opts = LineOptions {
            per_line_action: "enter".into(),
            skip_blank: true,
            skip_comment: true,
            line_wait_ms: 100,
            act_on_last: false,
        };
        let lp = build_line_program(text, &opts).unwrap();
        assert_eq!(lp.line_count, 3);
        assert_eq!(lp.line_starts.len(), 3);
        assert_eq!(lp.warnings.len(), 0);
        // 行 3: "hello" (1 个 Text step) + ENTER + WAIT
        assert_eq!(lp.steps[lp.line_starts[0]], text_step("hello"));
        assert!(lp.steps[lp.line_starts[0] + 1].is_enter());
        assert!(lp.steps[lp.line_starts[0] + 2].is_wait());
        // 末行不追加动作
        let last_start = lp.line_starts[2];
        assert_eq!(lp.steps[last_start], text_step("end"));
        assert_eq!(lp.steps.len(), last_start + 1);
    }

    #[test]
    fn line_program_act_on_last_and_chinese_alias() {
        let opts = LineOptions {
            per_line_action: "回车".into(),
            act_on_last: true,
            line_wait_ms: 0,
            ..LineOptions::default()
        };
        let lp = build_line_program("a\nb", &opts).unwrap();
        assert_eq!(lp.line_count, 2);
        assert_eq!(lp.warnings.len(), 0);
        let enters = lp.steps.iter().filter(|s| s.is_enter()).count();
        assert_eq!(enters, 2);
    }

    #[test]
    fn line_program_unknown_action_errors() {
        let opts = LineOptions {
            per_line_action: "NOTAKEY".into(),
            ..LineOptions::default()
        };
        assert!(build_line_program("a", &opts).is_err());
    }

    #[test]
    fn line_program_warning_keeps_original_line_numbers() {
        let opts = LineOptions::default();
        let lp = build_line_program("first\n\n{UNKNOWN}\nlast", &opts).unwrap();
        assert_eq!(lp.line_count, 3);
        assert_eq!(lp.warnings.len(), 1);
        assert_eq!(lp.warnings[0].line, 3);
    }

    #[test]
    fn split_lines_python_semantics() {
        assert_eq!(split_lines("a\nb\n"), vec!["a", "b"]);
        assert_eq!(split_lines("a\r\nb"), vec!["a", "b"]);
        assert_eq!(split_lines("a\n\n"), vec!["a", ""]);
        assert_eq!(split_lines(""), Vec::<String>::new());
        assert_eq!(split_lines("a\rb"), vec!["a", "b"]);
        assert_eq!(split_lines("a\u{2028}b"), vec!["a", "b"]);
    }
}
