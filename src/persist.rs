//! 设置持久化：只存参数，绝不落盘正文/断点/预览。
//!
//! 位置：`%APPDATA%\keyboard-typer\settings.json`，可用 `KEYBOARD_TYPER_DATA_DIR` 覆盖。
//! 读取永不阻断启动：缺文件→默认；损坏→备份为 `.bak` 后默认；字段类型错→逐字段回退。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::constants::*;
use crate::settings::{LineSettings, MODE_BLOCK, MODE_LINE, TypingSettings, parse_int};

/// 持久化 schema 版本。
pub const SETTINGS_SCHEMA: u32 = 1;
/// 吉祥物选项。
pub const MASCOT_CLAWD: &str = "clawd";
pub const MASCOT_DEEPY: &str = "deepy";

/// 应用级设置 = 录入参数 + 目标锁定 + 吉祥物选择。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub typing: TypingSettings,
    pub lock_target: bool,
    pub mascot: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            typing: TypingSettings::default(),
            lock_target: true,
            mascot: MASCOT_CLAWD.to_string(),
        }
    }
}

impl AppSettings {
    /// 规范化：夹取/校验每个字段，保证非法值回退默认。
    pub fn normalized(mut self) -> Self {
        let t = &mut self.typing;
        t.char_delay_ms = t
            .char_delay_ms
            .clamp(CHAR_DELAY_RANGE_MS.0, CHAR_DELAY_RANGE_MS.1);
        t.enter_delay_ms = t
            .enter_delay_ms
            .clamp(ENTER_DELAY_RANGE_MS.0, ENTER_DELAY_RANGE_MS.1);
        t.repeat = t.repeat.clamp(REPEAT_RANGE.0, REPEAT_RANGE.1);
        t.countdown = t.countdown.clamp(COUNTDOWN_RANGE.0, COUNTDOWN_RANGE.1);
        if t.mode != MODE_LINE && t.mode != MODE_BLOCK {
            t.mode = MODE_BLOCK.to_string();
        }
        t.line.wait_ms = t
            .line
            .wait_ms
            .clamp(LINE_WAIT_RANGE_MS.0, LINE_WAIT_RANGE_MS.1);
        if self.mascot != MASCOT_CLAWD && self.mascot != MASCOT_DEEPY {
            self.mascot = MASCOT_CLAWD.to_string();
        }
        self
    }
}

/// 读取结果分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// 成功读取。
    Loaded,
    /// 文件不存在，使用默认。
    Missing,
    /// JSON 损坏，已备份为 `.bak`（若备份失败仍继续默认）。
    Corrupt,
}

/// 数据目录：环境变量覆盖 > `%APPDATA%\keyboard-typer` > `%LOCALAPPDATA%\keyboard-typer` > 系统临时目录。
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("KEYBOARD_TYPER_DATA_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    for key in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(key)
            && !base.is_empty()
        {
            return PathBuf::from(base).join(APP_NAME);
        }
    }
    std::env::temp_dir().join(APP_NAME)
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

// ---------------------------------------------------------------- 序列化

fn bool_field(map: &Map<String, Value>, key: &str, default: bool) -> bool {
    map.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// 数字字段：接受 JSON 整数；数字字符串按界面同口径解析；其余（浮点、null、对象）回退默认。
fn int_field(map: &Map<String, Value>, key: &str, default: u32, bounds: (u32, u32)) -> u32 {
    match map.get(key) {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.clamp(bounds.0 as i64, bounds.1 as i64) as u32
            } else if let Some(u) = n.as_u64() {
                u.min(bounds.1 as u64) as u32
            } else {
                default
            }
        }
        Some(Value::String(s)) => parse_int(s, default, bounds),
        _ => default,
    }
}

fn string_field<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(Value::as_str)
}

/// 从宽松的 JSON 对象解析设置；类型错的字段逐个回退默认。
pub fn parse_settings(root: &Value) -> Option<AppSettings> {
    let map = root.as_object()?;
    let defaults = AppSettings::default();
    let dt = &defaults.typing;

    let char_delay_ms = int_field(map, "char_delay_ms", dt.char_delay_ms, CHAR_DELAY_RANGE_MS);
    let enter_delay_ms = int_field(
        map,
        "enter_delay_ms",
        dt.enter_delay_ms,
        ENTER_DELAY_RANGE_MS,
    );
    let repeat = int_field(map, "repeat", dt.repeat, REPEAT_RANGE);
    let countdown = int_field(map, "countdown_s", dt.countdown, COUNTDOWN_RANGE);
    let bypass_ime = bool_field(map, "bypass_ime", dt.bypass_ime);
    let parse_keys = bool_field(map, "parse_keys", dt.parse_keys);
    let lock_target = bool_field(map, "lock_target", defaults.lock_target);
    let mode = match string_field(map, "mode") {
        Some(m) if m == MODE_LINE || m == MODE_BLOCK => m.to_string(),
        _ => MODE_BLOCK.to_string(),
    };

    let default_line = LineSettings::default();
    let line = match map.get("line").and_then(Value::as_object) {
        Some(lm) => LineSettings {
            per_line_action: string_field(lm, "action")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default_line.per_line_action.clone()),
            wait_ms: int_field(lm, "wait_ms", default_line.wait_ms, LINE_WAIT_RANGE_MS),
            act_on_last: bool_field(lm, "act_on_last", default_line.act_on_last),
            skip_blank: bool_field(lm, "skip_blank", default_line.skip_blank),
            skip_comment: bool_field(lm, "skip_comment", default_line.skip_comment),
        },
        None => default_line,
    };

    let mascot = match string_field(map, "mascot") {
        Some(MASCOT_DEEPY) => MASCOT_DEEPY.to_string(),
        _ => MASCOT_CLAWD.to_string(),
    };

    Some(
        AppSettings {
            typing: TypingSettings {
                char_delay_ms,
                enter_delay_ms,
                repeat,
                bypass_ime,
                countdown,
                parse_keys,
                mode,
                line,
            },
            lock_target,
            mascot,
        }
        .normalized(),
    )
}

/// 序列化成稳定的 JSON（字段顺序固定，便于 diff）。
pub fn to_json(settings: &AppSettings) -> Value {
    let s = &settings.typing;
    let l = &s.line;
    serde_json::json!({
        "schema": SETTINGS_SCHEMA,
        "char_delay_ms": s.char_delay_ms,
        "enter_delay_ms": s.enter_delay_ms,
        "repeat": s.repeat,
        "countdown_s": s.countdown,
        "bypass_ime": s.bypass_ime,
        "parse_keys": s.parse_keys,
        "lock_target": settings.lock_target,
        "mode": s.mode,
        "line": {
            "action": l.per_line_action,
            "wait_ms": l.wait_ms,
            "act_on_last": l.act_on_last,
            "skip_blank": l.skip_blank,
            "skip_comment": l.skip_comment,
        },
        "mascot": settings.mascot,
    })
}

// ---------------------------------------------------------------- 读取/写入

/// 读取设置文件。永不 panic；损坏时把原文件改名为 `settings.json.bak` 并返回默认。
pub fn load_from(path: &Path) -> (AppSettings, LoadOutcome) {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return (AppSettings::default(), LoadOutcome::Missing);
        }
        Err(_) => return (AppSettings::default(), LoadOutcome::Missing),
    };
    let parsed = serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| parse_settings(&v));
    match parsed {
        Some(settings) => (settings, LoadOutcome::Loaded),
        None => {
            let backup = path.with_extension("json.bak");
            let _ = fs::rename(path, backup);
            (AppSettings::default(), LoadOutcome::Corrupt)
        }
    }
}

pub fn load() -> (AppSettings, LoadOutcome) {
    load_from(&settings_path())
}

/// 原子写入：同目录临时文件 → fsync → rename 覆盖。先建目录。
pub fn save_to(path: &Path, settings: &AppSettings) -> io::Result<()> {
    let normalized = settings.clone().normalized();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&to_json(&normalized))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

pub fn save(settings: &AppSettings) -> io::Result<()> {
    save_to(&settings_path(), settings)
}

/// 用户改参数/切换吉祥物后 300ms 防抖的轻量助手（时间由调用方传入 `now_ms`）。
#[derive(Clone, Debug, Default)]
pub struct SaveDebounce {
    pending: Option<u64>,
}

impl SaveDebounce {
    /// 记一次待写，返回本次触发时刻（毫秒）。
    pub fn mark(&mut self, now_ms: u64) -> u64 {
        self.pending = Some(now_ms);
        now_ms
    }

    pub fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// 是否到点可以写；到点后清除待写标记。
    pub fn due(&mut self, now_ms: u64) -> bool {
        if let Some(at) = self.pending
            && now_ms.saturating_sub(at) >= 300
        {
            self.pending = None;
            return true;
        }
        false
    }

    /// 关窗时立即取走待写标记。
    pub fn take(&mut self) -> bool {
        self.pending.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::LineSettings;

    fn sample() -> AppSettings {
        AppSettings {
            typing: TypingSettings {
                char_delay_ms: 12,
                enter_delay_ms: 34,
                repeat: 5,
                bypass_ime: false,
                countdown: 0,
                parse_keys: true,
                mode: MODE_LINE.to_string(),
                line: LineSettings {
                    per_line_action: "Tab".into(),
                    wait_ms: 100,
                    act_on_last: true,
                    skip_blank: false,
                    skip_comment: false,
                },
            },
            lock_target: false,
            mascot: "deepy".into(),
        }
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (s, outcome) = load_from(&path);
        assert_eq!(outcome, LoadOutcome::Missing);
        assert_eq!(s, AppSettings::default());
    }

    #[test]
    fn roundtrip_preserves_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = sample();
        save_to(&path, &s).unwrap();
        let (back, outcome) = load_from(&path);
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(back, s.normalized());
    }

    #[test]
    fn corrupt_json_is_backed_up_and_defaults_returned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{not json").unwrap();
        let (s, outcome) = load_from(&path);
        assert_eq!(outcome, LoadOutcome::Corrupt);
        assert_eq!(s, AppSettings::default());
        assert!(path.with_extension("json.bak").exists());
        assert!(!path.exists());
    }

    #[test]
    fn wrong_field_types_fall_back_per_field() {
        let v = serde_json::json!({
            "char_delay_ms": "abc",
            "enter_delay_ms": 999999,
            "repeat": 7,
            "bypass_ime": "yes",
            "parse_keys": true,
            "mode": 5,
            "mascot": "kitty",
            "unknown": {"a": 1},
            "line": {"action": 3, "wait_ms": -5}
        });
        let s = parse_settings(&v).unwrap();
        assert_eq!(s.typing.char_delay_ms, 50);
        assert_eq!(s.typing.enter_delay_ms, 5000);
        assert_eq!(s.typing.repeat, 7);
        assert!(s.typing.bypass_ime);
        assert!(s.typing.parse_keys);
        assert_eq!(s.typing.mode, MODE_BLOCK);
        assert_eq!(s.mascot, MASCOT_CLAWD);
        assert_eq!(s.typing.line.wait_ms, 0);
        assert_eq!(s.typing.line.per_line_action, "none");
    }

    #[test]
    fn never_persists_text_or_resume() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let secret = "SECRET-BODY-不要落盘-12345";
        let s = sample();
        save_to(&path, &s).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains(secret));
        assert!(!raw.contains("text"));
        assert!(!raw.contains("resume"));
        let v: Value = serde_json::from_str(&raw).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        for k in keys {
            assert!(
                !["text", "body", "content", "resume", "preview", "offset"].contains(&k),
                "unexpected key {k}"
            );
        }
        assert_eq!(v["schema"], 1);
    }

    #[test]
    fn normalized_clamps_out_of_range() {
        let s = AppSettings {
            typing: TypingSettings {
                char_delay_ms: 99999,
                enter_delay_ms: 0,
                repeat: 0,
                countdown: 99,
                mode: "weird".into(),
                line: LineSettings {
                    wait_ms: 999999,
                    ..LineSettings::default()
                },
                ..TypingSettings::default()
            },
            lock_target: true,
            mascot: "other".into(),
        }
        .normalized();
        assert_eq!(s.typing.char_delay_ms, 2000);
        assert_eq!(s.typing.repeat, 1);
        assert_eq!(s.typing.countdown, 30);
        assert_eq!(s.typing.mode, MODE_BLOCK);
        assert_eq!(s.typing.line.wait_ms, 60000);
        assert_eq!(s.mascot, MASCOT_CLAWD);
    }

    #[test]
    fn debounce_fires_after_300ms() {
        let mut d = SaveDebounce::default();
        assert!(!d.due(100));
        d.mark(1000);
        assert!(!d.due(1200));
        assert!(d.is_pending());
        assert!(d.due(1300));
        assert!(!d.due(1300));
        d.mark(2000);
        assert!(d.take());
        assert!(!d.take());
    }
}
