//! 把界面上的输入框字符串解析成强类型的设置对象。
//!
//! 与旧版 `settings.py` 同语义：非法输入退回默认值而不是报错；整数超界夹取。
//! 文本数字接受前后空白、正负号、下划线；浮点串（如 `50.0`）回退默认。

use crate::constants::*;
use crate::model::{
    LineAction, LineOptions, LineProgram, Modifiers, Step, TypingJob, build_line_program, key_step,
    parse_line_action, wait_step,
};

/// 整段模式：把正文当成一段连续内容。
pub const MODE_BLOCK: &str = "block";
/// 逐行模式：每行一段内容，可追加行尾动作与行间等待。
pub const MODE_LINE: &str = "line";

/// 宽松解析整数并夹到 `bounds` 闭区间；失败返回 `default`。
pub fn parse_int(value: &str, default: u32, bounds: (u32, u32)) -> u32 {
    let text = value.trim();
    let parsed: Option<i64> = if let Some(hex) = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .or_else(|| text.strip_prefix("+0x"))
        .or_else(|| text.strip_prefix("+0X"))
    {
        i64::from_str_radix(&hex.replace('_', ""), 16).ok()
    } else if let Some(neg) = text.strip_prefix('-') {
        // 负号开头按十进制（不接受 -0x）。
        neg.replace('_', "")
            .parse::<i64>()
            .ok()
            .and_then(|v| v.checked_neg())
    } else {
        let body = text.strip_prefix('+').unwrap_or(text).replace('_', "");
        body.parse::<i64>().ok()
    };
    let Some(number) = parsed else {
        return default;
    };
    let (low, high) = bounds;
    number.clamp(low as i64, high as i64) as u32
}

/// 逐行模式参数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSettings {
    /// 行尾动作：`none` 或键名（`enter` / `tab` / `F5` / `回车`）。
    pub per_line_action: String,
    /// 行与行之间的等待（毫秒）。
    pub wait_ms: u32,
    /// 最后一行是否也执行行尾动作。
    pub act_on_last: bool,
    pub skip_blank: bool,
    pub skip_comment: bool,
}

impl Default for LineSettings {
    fn default() -> Self {
        Self {
            per_line_action: crate::model::LINE_ACTION_NONE.to_string(),
            wait_ms: 0,
            act_on_last: false,
            skip_blank: true,
            skip_comment: true,
        }
    }
}

impl LineSettings {
    pub fn from_strings(
        action: &str,
        wait: &str,
        act_on_last: bool,
        skip_blank: bool,
        skip_comment: bool,
    ) -> Self {
        Self {
            per_line_action: action.trim().to_string(),
            wait_ms: parse_int(wait, 0, LINE_WAIT_RANGE_MS),
            act_on_last,
            skip_blank,
            skip_comment,
        }
    }

    pub fn to_options(&self) -> LineOptions {
        LineOptions {
            per_line_action: self.per_line_action.clone(),
            skip_blank: self.skip_blank,
            skip_comment: self.skip_comment,
            line_wait_ms: self.wait_ms,
            act_on_last: self.act_on_last,
        }
    }
}

/// 界面可调的全部参数。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypingSettings {
    pub char_delay_ms: u32,
    pub enter_delay_ms: u32,
    pub repeat: u32,
    pub bypass_ime: bool,
    pub countdown: u32,
    /// 是否把正文里的 `{TAB}` / `{WAIT 500}` 解析成按键动作（默认关闭）。
    pub parse_keys: bool,
    /// `block` 或 `line`。
    pub mode: String,
    /// 逐行模式的参数；整段模式下不参与执行，也不参与断点匹配。
    pub line: LineSettings,
}

impl Default for TypingSettings {
    fn default() -> Self {
        Self {
            char_delay_ms: DEFAULT_CHAR_DELAY_MS,
            enter_delay_ms: DEFAULT_ENTER_DELAY_MS,
            repeat: DEFAULT_REPEAT,
            bypass_ime: true,
            countdown: DEFAULT_COUNTDOWN_SECONDS,
            parse_keys: false,
            mode: MODE_BLOCK.to_string(),
            line: LineSettings::default(),
        }
    }
}

impl TypingSettings {
    #[allow(clippy::too_many_arguments)]
    pub fn from_strings(
        char_delay: &str,
        enter_delay: &str,
        repeat: &str,
        bypass_ime: bool,
        countdown: &str,
        parse_keys: bool,
        mode: &str,
        line: &LineSettings,
    ) -> Self {
        Self {
            char_delay_ms: parse_int(char_delay, DEFAULT_CHAR_DELAY_MS, CHAR_DELAY_RANGE_MS),
            enter_delay_ms: parse_int(enter_delay, DEFAULT_ENTER_DELAY_MS, ENTER_DELAY_RANGE_MS),
            repeat: parse_int(repeat, DEFAULT_REPEAT, REPEAT_RANGE),
            bypass_ime,
            countdown: parse_int(countdown, DEFAULT_COUNTDOWN_SECONDS, COUNTDOWN_RANGE),
            parse_keys,
            mode: if mode == MODE_LINE || mode == MODE_BLOCK {
                mode.to_string()
            } else {
                MODE_BLOCK.to_string()
            },
            line: line.clone(),
        }
    }

    pub fn is_line_mode(&self) -> bool {
        self.mode == MODE_LINE
    }

    pub fn to_job(&self, text: &str, lock_target: bool) -> TypingJob {
        TypingJob {
            text: text.to_string(),
            char_delay_ms: self.char_delay_ms,
            enter_delay_ms: self.enter_delay_ms,
            repeat: self.repeat,
            countdown_s: self.countdown,
            bypass_ime: self.bypass_ime,
            lock_target,
        }
    }
}

/// 真正影响「引擎会发什么」的设置子集，用于断点匹配。
///
/// 整段模式不含逐行参数（避免禁用的参数变化让断点失效）；倒计时 / 目标锁定与
/// 断点无关也不参与。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeSettings {
    pub mode: String,
    pub parse_keys: bool,
    pub bypass_ime: bool,
    pub char_delay_ms: u32,
    pub enter_delay_ms: u32,
    pub repeat: u32,
    pub line: Option<LineSettings>,
}

impl ResumeSettings {
    pub fn from_settings(settings: &TypingSettings) -> Self {
        let line_mode = settings.is_line_mode();
        Self {
            mode: settings.mode.clone(),
            parse_keys: settings.parse_keys,
            bypass_ime: settings.bypass_ime,
            char_delay_ms: settings.char_delay_ms,
            enter_delay_ms: settings.enter_delay_ms,
            repeat: settings.repeat,
            line: if line_mode {
                Some(settings.line.clone())
            } else {
                None
            },
        }
    }
}

/// 一次录入的断点快照：正文 + 设置 + 位置。只存在于内存，绝不落盘或进日志。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumePoint {
    pub text: String,
    pub settings: ResumeSettings,
    pub offset: usize,
    pub total: usize,
}

impl ResumePoint {
    /// 只有 `0 < offset < total` 才值得提供续录。
    pub fn can_resume(&self) -> bool {
        self.offset > 0 && self.offset < self.total
    }

    /// 正文、模式与所有生效参数都没变，才能按这个断点续录。
    pub fn matches(&self, text: &str, settings: &TypingSettings) -> bool {
        text == self.text && ResumeSettings::from_settings(settings) == self.settings
    }
}

/// 一次任务的「已解析动作」（界面先解析一次再交给引擎）。
///
/// * 整段模式 + 解析关闭：纯文本路径（按字符延时/回车延时直发）；
/// * 整段模式 + 解析开启：`parse_script` 的结果；
/// * 逐行模式：行程序（每行始终解析按键标记）+ `line_starts`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedJob {
    pub job: TypingJob,
    /// 已解析的动作程序；整段+解析关时为空，引擎按正文逐字发送。
    pub program: Vec<Step>,
    /// 逐行模式下每行首个动作在「单轮动作序列」中的 0 基下标。
    pub line_starts: Option<Vec<usize>>,
    pub line_count: Option<usize>,
    /// 本次解析得到的提示（未知标记等）。
    pub warnings: Vec<String>,
    /// 预计动作数（含重复轮次与轮次分隔回车）。
    pub total_actions: usize,
    pub ends_with_newline: bool,
}

impl PreparedJob {
    pub fn is_line(&self) -> bool {
        self.line_starts.is_some()
    }
}

/// 行程序的错误（未知行尾动作）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrepareError {
    LineAction(String),
    TooLong(usize),
}

impl std::fmt::Display for PrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PrepareError::LineAction(msg) => write!(f, "{msg}"),
            PrepareError::TooLong(len) => {
                write!(f, "正文长度 {len} 超过上限 {MAX_INPUT_CHARS}")
            }
        }
    }
}

impl std::error::Error for PrepareError {}

/// 校验正文长度（归一化后）并返回规范化文本。
pub fn check_text_length(text: &str) -> Result<String, PrepareError> {
    let normalized = crate::model::normalized_text(text);
    if normalized.chars().count() > MAX_INPUT_CHARS {
        return Err(PrepareError::TooLong(normalized.chars().count()));
    }
    Ok(normalized)
}

/// 按当前设置构造「实际会执行」的动作程序。
pub fn prepare_job(
    text: &str,
    settings: &TypingSettings,
    lock_target: bool,
) -> Result<PreparedJob, PrepareError> {
    let normalized = check_text_length(text)?;
    let mut job = settings.to_job(&normalized, lock_target);
    job.text = normalized.clone();

    if settings.is_line_mode() {
        let program = build_line_program(&normalized, &settings.line.to_options())
            .map_err(PrepareError::LineAction)?;
        let warnings = program
            .warnings
            .iter()
            .map(|item| crate::preview::format_line_warning(item.line, &item.warning))
            .collect();
        let total = crate::model::count_repeated(&program.steps, settings.repeat, false);
        return Ok(PreparedJob {
            job,
            program: program.steps,
            line_starts: Some(program.line_starts),
            line_count: Some(program.line_count),
            warnings,
            total_actions: total,
            ends_with_newline: false,
        });
    }

    if settings.parse_keys {
        let result = crate::script::parse_script(&normalized);
        let warnings = result
            .warnings
            .iter()
            .map(crate::preview::format_warning)
            .collect();
        let ends_with_newline = normalized.ends_with('\n');
        let total = crate::model::count_repeated(&result.steps, settings.repeat, ends_with_newline);
        return Ok(PreparedJob {
            job,
            program: result.steps,
            line_starts: None,
            line_count: None,
            warnings,
            total_actions: total,
            ends_with_newline,
        });
    }

    let total = crate::model::count_strokes(&normalized, settings.repeat);
    let ends_with_newline = normalized.ends_with('\n');
    Ok(PreparedJob {
        job,
        program: Vec::new(),
        line_starts: None,
        line_count: None,
        warnings: Vec::new(),
        total_actions: total,
        ends_with_newline,
    })
}

/// 只算出「每轮的程序」供预览/耗时估算用（不重复展开轮次）。
pub fn round_program(text: &str, settings: &TypingSettings) -> Result<Vec<Step>, PrepareError> {
    if settings.is_line_mode() {
        let program = build_line_program(text, &settings.line.to_options())
            .map_err(PrepareError::LineAction)?;
        return Ok(program.steps);
    }
    if settings.parse_keys {
        return Ok(crate::script::parse_script(text).steps);
    }
    // 纯文本：逐字符 Step（换行 → 回车键），不解析标记。
    let mut steps = Vec::new();
    let mut buf = String::new();
    for ch in text.chars() {
        if ch == '\n' {
            if !buf.is_empty() {
                steps.push(Step::Text(std::mem::take(&mut buf)));
            }
            steps.push(key_step(VK_RETURN, Modifiers::new(), 1));
        } else {
            buf.push(ch);
        }
    }
    if !buf.is_empty() {
        steps.push(Step::Text(buf));
    }
    Ok(steps)
}

/// 行程序的轻量包装（供预览/测试直接使用）。
pub fn line_program(text: &str, settings: &TypingSettings) -> Result<LineProgram, PrepareError> {
    build_line_program(text, &settings.line.to_options()).map_err(PrepareError::LineAction)
}

/// 行尾动作是否是合法值（供设置界面校验）。
pub fn validate_line_action(action: &str) -> Result<LineAction, String> {
    parse_line_action(action).map(LineAction)
}

/// 行尾动作的展示名（未知动作回退 `无`）。
pub fn line_action_label(action: &str) -> String {
    parse_line_action(action)
        .ok()
        .and_then(|a| a)
        .and_then(|step| match step {
            Step::Key { vk, mods, .. } => {
                if mods.is_empty() {
                    crate::keymap::display(vk)
                } else {
                    None
                }
            }
            _ => None,
        })
        .unwrap_or_else(|| "无".to_string())
}

/// 逐行模式下判断一行是否被跳过（空白/注释，与构建程序时同一口径）。
pub fn line_is_skipped(body: &str, opts: &LineOptions) -> bool {
    (opts.skip_blank && body.trim().is_empty())
        || (opts.skip_comment && body.trim_start().starts_with('#'))
}

/// 生成逐行程序中「只含行间等待」的动作（测试与预览校验用）。
pub fn wait_steps(program: &[Step]) -> Vec<u32> {
    program
        .iter()
        .filter_map(|s| match s {
            Step::Wait { ms } => Some(*ms),
            _ => None,
        })
        .collect()
}

pub fn _unused_wait(ms: u32) -> Step {
    wait_step(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_int_defaults_and_clamps() {
        assert_eq!(parse_int("", 50, (0, 2000)), 50);
        assert_eq!(parse_int("abc", 50, (0, 2000)), 50);
        assert_eq!(parse_int("50.0", 50, (0, 2000)), 50);
        assert_eq!(parse_int(" 120 ", 50, (0, 2000)), 120);
        assert_eq!(parse_int("-5", 50, (0, 2000)), 0);
        assert_eq!(parse_int("99999", 50, (0, 2000)), 2000);
        assert_eq!(parse_int("1_000", 50, (0, 2000)), 1000);
        assert_eq!(parse_int("+30", 1, (1, 9999)), 30);
        assert_eq!(parse_int("0x10", 50, (0, 2000)), 16);
    }

    #[test]
    fn settings_defaults_and_from_strings() {
        let s = TypingSettings::default();
        assert_eq!(s.char_delay_ms, 50);
        assert_eq!(s.enter_delay_ms, 150);
        assert_eq!(s.repeat, 1);
        assert_eq!(s.countdown, 5);
        assert!(s.bypass_ime);
        assert!(!s.parse_keys);
        assert_eq!(s.mode, MODE_BLOCK);
        assert!(s.line.per_line_action == "none");

        let s2 = TypingSettings::from_strings(
            "bad",
            "99999",
            "0",
            false,
            "-1",
            true,
            "weird",
            &LineSettings::from_strings("回车", "100", true, false, false),
        );
        assert_eq!(s2.char_delay_ms, 50);
        assert_eq!(s2.enter_delay_ms, 5000);
        assert_eq!(s2.repeat, 1);
        assert!(!s2.bypass_ime);
        assert_eq!(s2.countdown, 0);
        assert!(s2.parse_keys);
        assert_eq!(s2.mode, MODE_BLOCK);
        assert_eq!(s2.line.wait_ms, 100);
        assert!(s2.line.act_on_last);
    }

    #[test]
    fn line_mode_invalid_action_falls_back_none_in_parse() {
        // 显式非法动作在 prepare 时报错，由界面负责回退到 none。
        let s = TypingSettings {
            mode: MODE_LINE.to_string(),
            line: LineSettings::from_strings("不存在的键", "0", false, true, true),
            ..TypingSettings::default()
        };
        assert!(matches!(
            prepare_job("a", &s, true),
            Err(PrepareError::LineAction(_))
        ));
    }

    #[test]
    fn too_long_text_rejected() {
        let s = TypingSettings::default();
        let huge = "a".repeat(MAX_INPUT_CHARS + 1);
        assert_eq!(
            check_text_length(&huge).unwrap_err(),
            PrepareError::TooLong(MAX_INPUT_CHARS + 1)
        );
        assert!(prepare_job(&huge, &s, true).is_err());
    }

    #[test]
    fn resume_settings_ignore_line_params_in_block_mode() {
        let mut s = TypingSettings::default();
        let point = ResumePoint {
            text: "abc".into(),
            settings: ResumeSettings::from_settings(&s),
            offset: 1,
            total: 3,
        };
        assert!(point.matches("abc", &s));
        s.line.wait_ms = 500;
        s.countdown = 0;
        assert!(
            point.matches("abc", &s),
            "block 模式下逐行参数与倒计时不参与匹配"
        );
        s.parse_keys = true;
        assert!(!point.matches("abc", &s));
        assert!(!point.matches("abd", &s));
    }

    #[test]
    fn resume_settings_include_line_params_in_line_mode() {
        let mut s = TypingSettings {
            mode: MODE_LINE.to_string(),
            ..TypingSettings::default()
        };
        let point = ResumePoint {
            text: "a\nb".into(),
            settings: ResumeSettings::from_settings(&s),
            offset: 1,
            total: 2,
        };
        s.line.wait_ms = 500;
        assert!(!point.matches("a\nb", &s));
    }

    #[test]
    fn resume_point_can_resume_bounds() {
        let mk = |offset| ResumePoint {
            text: "x".into(),
            settings: ResumeSettings::from_settings(&TypingSettings::default()),
            offset,
            total: 3,
        };
        assert!(!mk(0).can_resume());
        assert!(mk(1).can_resume());
        assert!(!mk(3).can_resume());
    }

    #[test]
    fn prepare_job_block_parse_off_vs_on() {
        let text = "a{TAB}b";
        let off = prepare_job(text, &TypingSettings::default(), true).unwrap();
        assert_eq!(off.total_actions, 7);
        assert!(off.program.is_empty());

        let on = TypingSettings {
            parse_keys: true,
            ..TypingSettings::default()
        };
        let on = prepare_job(text, &on, true).unwrap();
        assert_eq!(on.total_actions, 3); // a, TAB, b
        assert!(on.warnings.is_empty()); // {TAB} 是合法标记，不该有警告
    }

    #[test]
    fn prepare_job_line_skips_blank_and_comment() {
        let s = TypingSettings {
            mode: MODE_LINE.to_string(),
            line: LineSettings::from_strings("enter", "100", false, true, true),
            ..TypingSettings::default()
        };
        let p = prepare_job("a\n\n# skip\nb", &s, true).unwrap();
        assert_eq!(p.line_count, Some(2));
        // act_on_last=false → 最后一行不加行尾动作：a ENTER WAIT100 b
        assert_eq!(p.program.len(), 4);
        assert_eq!(p.total_actions, 4);
    }

    #[test]
    fn round_program_for_block_parse_off_is_literal() {
        let steps = round_program("a\n{TAB}", &TypingSettings::default()).unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Text("a".into()),
                key_step(VK_RETURN, Modifiers::new(), 1),
                Step::Text("{TAB}".into()),
            ]
        );
    }
}
