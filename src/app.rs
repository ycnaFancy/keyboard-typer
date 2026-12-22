//! 应用状态与事件分发：把引擎事件、热键与界面动作翻译成可测试的纯逻辑。
//!
//! `App` 同时持有 eframe 应用所需的界面状态；不依赖 `egui::Context` 的逻辑方法
//! （开始/断点/提示/事件处理）可直接在单元测试里用假后端驱动真引擎验证。

use eframe::egui;
use std::sync::Arc;
use std::time::Instant;

use crate::constants::*;
use crate::engine::{Engine, TypingState};
use crate::events::{EVENT_DRAIN_BATCH, Event, EventBus};
use crate::hotkeys::{HotkeyAction, HotkeyMonitor};
use crate::model::normalized_text;
use crate::persist::{self, AppSettings, SaveDebounce};
use crate::preview::{
    PreviewData, build_preview, estimate_program, estimate_text, format_duration,
};
use crate::script::{count_markers, parse_script};
use crate::settings::{PreparedJob, ResumePoint, TypingSettings, line_program, prepare_job};
use crate::ui::mascot::{MascotAnim, MascotKind, MascotLib, Mood};
use crate::ui::theme;

/// 千位分组（仅用于界面文案的易读性，如 200000 → `200,000`）。
pub fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 行尾提示行的强调级别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadlineKind {
    /// 普通提示（待机说明、校验未通过等）。
    Hint,
    /// 倒计时数字 / 「开始录入！」：大号粗体强调色。
    Countdown,
    /// 焦点切换等需要注意的说明。
    Notice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    Error,
    Privilege,
}

/// 窗口内横幅（录入期错误 / 权限受阻）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub kind: BannerKind,
    pub text: String,
}

/// 窗口内确认 / 提示浮层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalKind {
    Info,
    Error,
    ConfirmWarnings,
    ConfirmLarge,
    ConfirmClear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modal {
    pub title: String,
    pub message: String,
    pub kind: ModalKind,
    /// 确认按钮文案（仅 Confirm 类使用）。
    pub confirm_label: &'static str,
}

/// 待确认的启动参数（警告确认 / 规模确认后继续启动用）。
#[derive(Clone)]
struct PendingStart {
    content: String,
    settings: TypingSettings,
    prepared: PreparedJob,
    chars: usize,
    from_hotkey: bool,
}

/// 提示框关闭后要接着做的事。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterModal {
    /// 断点失效：提示后从头开始录入。
    StartFresh,
}

/// 本轮任务快照（只存在内存；用于剩余时间与完成文案）。
#[derive(Clone, Debug)]
pub struct JobSnapshot {
    pub text: String,
    pub settings: TypingSettings,
    pub total: usize,
    pub seconds: f64,
}

/// 预览浮层的数据（同一时刻只保留一份）。
#[derive(Clone)]
pub struct PreviewState {
    pub data: PreviewData,
}

pub struct App {
    pub(crate) bus: Arc<EventBus>,
    pub(crate) engine: Engine,
    pub(crate) settings: AppSettings,
    pub(crate) text: String,
    pub(crate) status: String,
    pub(crate) headline: String,
    pub(crate) headline_kind: HeadlineKind,
    pub(crate) estimate_line: String,
    pub(crate) marker_hint: Option<String>,
    prev_text: String,
    prev_typing: TypingSettings,
    prev_lock: bool,
    pub(crate) estimate_dirty_at: Option<u64>,
    save_debounce: SaveDebounce,
    pub(crate) resume_point: Option<ResumePoint>,
    pub(crate) job: Option<JobSnapshot>,
    pub(crate) banner: Option<Banner>,
    pub(crate) modal: Option<Modal>,
    pending_start: Option<PendingStart>,
    after_modal: Option<AfterModal>,
    pub(crate) preview: Option<PreviewState>,
    pub(crate) hotkeys: HotkeyMonitor,
    pub(crate) own_pid: u32,
    foreground_pid: Box<dyn Fn() -> u32 + Send>,
    pub(crate) requested_close: bool,
    hotkey_error_shown: Option<String>,
    started: Instant,
    pub(crate) now: u64,
    pub(crate) lib: Option<MascotLib>,
    pub(crate) anim: MascotAnim,
    anim_ms: u64,
    last_focused: Option<bool>,
    pub(crate) reset_undo: bool,
    /// 刚打开/已处理过当前用户输入：用于让浮层获得焦点。
    pub(crate) modal_fresh: bool,
    /// 「使用说明」折叠区是否展开。
    pub(crate) usage_open: bool,
}

fn default_foreground_pid() -> u32 {
    let hwnd = crate::win32_window::foreground_window();
    crate::win32_window::window_process_id(hwnd)
}

impl App {
    /// 生产路径：装好主题、字体、吉祥物素材，创建真引擎。
    pub fn new_native(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::setup_fonts(ctx);
        theme::install(ctx);
        let lib = MascotLib::load(ctx);
        let bus = Arc::new(EventBus::new());
        let backend = Arc::new(crate::win32_input::Win32KeyboardBackend::new());
        let probe = Arc::new(crate::win32_window::Win32Probe);
        let engine = Engine::new(bus.clone(), backend, probe);
        let (settings, outcome) = persist::load();
        let mut app = App::with_parts(
            engine,
            bus,
            settings,
            crate::win32_window::current_process_id(),
            Box::new(default_foreground_pid),
        );
        app.lib = Some(lib);
        app.hotkeys.prime();
        if outcome == persist::LoadOutcome::Corrupt {
            app.status = "设置文件损坏，已恢复默认".to_string();
        }
        app
    }

    /// 可注入前台窗口 PID 的构造：测试用。
    pub fn with_parts(
        engine: Engine,
        bus: Arc<EventBus>,
        settings: AppSettings,
        own_pid: u32,
        foreground_pid: Box<dyn Fn() -> u32 + Send>,
    ) -> Self {
        let settings = settings.normalized();
        let anim = MascotAnim::new(MascotKind::from_slug(&settings.mascot));
        let typing = settings.typing.clone();
        let lock = settings.lock_target;
        let mut app = Self {
            bus,
            engine,
            settings,
            text: String::new(),
            status: "就绪".to_string(),
            headline: IDLE_HINT.to_string(),
            headline_kind: HeadlineKind::Hint,
            estimate_line: String::new(),
            marker_hint: None,
            prev_text: String::new(),
            prev_typing: typing,
            prev_lock: lock,
            estimate_dirty_at: None,
            save_debounce: SaveDebounce::default(),
            resume_point: None,
            job: None,
            banner: None,
            modal: None,
            pending_start: None,
            after_modal: None,
            preview: None,
            hotkeys: HotkeyMonitor::new(),
            own_pid,
            foreground_pid,
            requested_close: false,
            hotkey_error_shown: None,
            started: Instant::now(),
            now: 0,
            lib: None,
            anim,
            anim_ms: 0,
            last_focused: None,
            reset_undo: false,
            modal_fresh: false,
            usage_open: false,
        };
        app.refresh_estimate();
        app
    }

    pub fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    pub fn state(&self) -> TypingState {
        self.engine.state()
    }

    pub fn can_edit(&self) -> bool {
        self.engine.state().can_edit()
    }

    /// 主窗口是否由本进程占前台（决定能否弹窗口内确认）。
    pub fn is_own_foreground(&self) -> bool {
        (self.foreground_pid)() == self.own_pid
    }

    pub fn modal_allowed(&self, from_hotkey: bool) -> bool {
        !from_hotkey || self.is_own_foreground()
    }

    // -------------------------------------------------------- 每帧驱动

    /// 每帧先于界面执行：收事件、轮询热键、检测文本/参数变化、防抖落盘。
    pub fn tick(&mut self, _ctx: &egui::Context) {
        let now = self.now_ms();
        self.now = now;
        self.pump_events();
        self.poll_hotkeys();
        self.sync_changes(now);
    }

    pub fn pump_events(&mut self) {
        loop {
            let events = self.bus.drain(EVENT_DRAIN_BATCH);
            if events.is_empty() {
                break;
            }
            for event in events {
                self.on_event(event);
            }
        }
    }

    pub fn poll_hotkeys(&mut self) {
        let fired = self.hotkeys.poll();
        if let Some(err) = self.hotkeys.last_error().map(str::to_string) {
            if self.hotkey_error_shown.as_deref() != Some(err.as_str()) {
                self.hotkey_error_shown = Some(err);
                self.status = "热键不可用".to_string();
            }
        } else {
            self.hotkey_error_shown = None;
        }
        for action in fired {
            self.handle_hotkey(action);
        }
    }

    /// 窗口焦点变化时重新取基线：切回来时仍按住的键不会被当作新按下。
    pub fn note_focus(&mut self, focused: bool) {
        if let Some(prev) = self.last_focused
            && prev != focused
            && focused
        {
            self.hotkeys.prime();
        }
        self.last_focused = Some(focused);
    }

    pub fn sync_changes(&mut self, now: u64) {
        if self.text != self.prev_text {
            self.prev_text = self.text.clone();
            self.invalidate_resume();
            self.estimate_dirty_at = Some(now);
        }
        if self.settings.typing != self.prev_typing || self.settings.lock_target != self.prev_lock {
            self.prev_typing = self.settings.typing.clone();
            self.prev_lock = self.settings.lock_target;
            self.invalidate_resume();
            self.estimate_dirty_at = Some(now);
            self.save_debounce.mark(now);
        }
        if let Some(at) = self.estimate_dirty_at
            && now.saturating_sub(at) >= ESTIMATE_DEBOUNCE_MS
        {
            self.estimate_dirty_at = None;
            self.refresh_estimate();
        }
        if self.save_debounce.due(now) {
            let _ = persist::save(&self.settings);
        }
    }

    /// 重新计算统计行与标记提示。
    pub fn refresh_estimate(&mut self) {
        self.estimate_line = self.estimate_summary();
        self.marker_hint = self.marker_hint_text();
    }

    pub fn estimate_summary(&self) -> String {
        let content = &self.text;
        let s = &self.settings.typing;
        let repeat = s.repeat.max(1);
        let head;
        let seconds;
        if s.is_line_mode() {
            match line_program(content, s) {
                Ok(lp) => {
                    let total = crate::model::count_repeated(&lp.steps, repeat, false);
                    head = format!("{} 行 / {} 个动作", grouped(lp.line_count), grouped(total));
                    seconds = estimate_program(&lp.steps, s, false).seconds;
                }
                Err(e) => return e.to_string(),
            }
        } else if s.parse_keys {
            let parsed = parse_script(content);
            let ends = normalized_text(content).ends_with('\n');
            let total = crate::model::count_repeated(&parsed.steps, repeat, ends);
            head = format!("共 {} 个动作", grouped(total));
            seconds = estimate_program(&parsed.steps, s, ends).seconds;
        } else {
            let chars = normalized_text(content).chars().count();
            head = format!("共 {} 字", grouped(chars));
            seconds = estimate_text(content, s).seconds;
        }
        let mut head = head;
        if s.repeat > 1 {
            head.push_str(&format!(" × {} 次", s.repeat));
        }
        format!("{head} · 预计 {}", format_duration(seconds.round() as u64))
    }

    pub fn marker_hint_text(&self) -> Option<String> {
        let s = &self.settings.typing;
        if s.parse_keys || s.is_line_mode() {
            return None;
        }
        let count = count_markers(&self.text);
        if count > 0 {
            Some(MARKER_HINT_TEMPLATE.replace("{count}", &count.to_string()))
        } else {
            None
        }
    }

    // -------------------------------------------------------- 事件处理

    pub fn on_event(&mut self, event: Event) {
        match event {
            Event::State(s) => self.on_state(s),
            Event::Countdown(n) => self.on_countdown(n),
            Event::Progress { index, total } => self.on_progress(index, total),
            Event::Line { current, total } => self.on_line(current, total),
            Event::Error(msg) => self.on_error(msg),
            Event::TargetLost(title) => self.on_target_lost(title),
            Event::PrivilegeBlocked(msg) => self.on_privilege_blocked(msg),
        }
    }

    fn on_state(&mut self, state: TypingState) {
        match state {
            TypingState::Countdown => {
                self.banner = None;
                self.status = "倒计时中…".to_string();
            }
            TypingState::Typing => {
                self.headline = "开始录入！".to_string();
                self.headline_kind = HeadlineKind::Countdown;
                self.status = "录入中…".to_string();
            }
            TypingState::Paused => {
                self.status = "已暂停".to_string();
            }
            other => {
                self.headline = IDLE_HINT.to_string();
                self.headline_kind = HeadlineKind::Hint;
                self.status = match other {
                    TypingState::Stopped => "已停止".to_string(),
                    TypingState::Finished => self.completion_text(),
                    TypingState::Failed => "录入中断".to_string(),
                    _ => "就绪".to_string(),
                };
                if matches!(other, TypingState::Stopped | TypingState::Failed) {
                    self.remember_resume_point();
                } else {
                    self.resume_point = None;
                }
            }
        }
    }

    fn on_countdown(&mut self, remaining: u32) {
        self.headline_kind = HeadlineKind::Countdown;
        if remaining > 0 {
            self.headline = format!("倒计时：{remaining} 秒，请切换到目标输入框！");
        } else {
            self.headline = "开始录入！".to_string();
        }
    }

    fn on_progress(&mut self, index: usize, total: usize) {
        if self.engine.state() == TypingState::Typing {
            self.status = format!(
                "录入中… {index}/{total} · 约剩 {}",
                self.remaining_text(index, total)
            );
        }
    }

    fn on_line(&mut self, line: usize, total: usize) {
        if self.engine.state() == TypingState::Typing {
            self.headline = format!("第 {line}/{total} 行");
            self.headline_kind = HeadlineKind::Countdown;
        }
    }

    fn on_error(&mut self, message: String) {
        self.status = "录入中断".to_string();
        self.banner = Some(Banner {
            kind: BannerKind::Error,
            text: format!("程序遇到错误，录入已停止：\n\n{message}"),
        });
    }

    fn on_target_lost(&mut self, title: String) {
        self.status = "已暂停：目标窗口已切换".to_string();
        self.headline_kind = HeadlineKind::Notice;
        self.headline = format!("焦点已切到「{title}」，切回目标窗口后按 F7 继续");
    }

    fn on_privilege_blocked(&mut self, message: String) {
        self.status = "目标权限更高，已停止".to_string();
        self.banner = Some(Banner {
            kind: BannerKind::Privilege,
            text: format!("{message}\n\n是否以管理员身份重新启动本程序？"),
        });
    }

    /// 按总耗时的剩余比例线性折算（O(1)，不扫正文）。
    pub fn remaining_text(&self, index: usize, total: usize) -> String {
        let Some(job) = &self.job else {
            return "0 秒".to_string();
        };
        if total == 0 || job.seconds <= 0.0 {
            return "0 秒".to_string();
        }
        let left = job.seconds * (total.saturating_sub(index)) as f64 / total as f64;
        format_duration(left.max(0.0).round() as u64)
    }

    /// 任务里动作的称呼：逐行或解析模式下叫「动作」，否则叫「击键」。
    pub fn action_noun(&self) -> &'static str {
        match &self.job {
            Some(job) if job.settings.is_line_mode() || job.settings.parse_keys => "动作",
            _ => "击键",
        }
    }

    pub fn completion_text(&self) -> String {
        let failed = self.engine.failed_count();
        let sent = self.engine.sent_count();
        if failed > 0 {
            return format!("完成（{sent} 次成功，{failed} 次被拦截）");
        }
        let total = self
            .job
            .as_ref()
            .map(|j| j.total)
            .filter(|t| *t > 0)
            .unwrap_or(sent as usize);
        let noun = self.action_noun();
        let measure = if noun == "动作" { "个" } else { "次" };
        format!("完成（共 {total} {measure}{noun}）")
    }

    pub fn resume_label(&self) -> Option<String> {
        let point = self.resume_point.as_ref()?;
        if !matches!(
            self.engine.state(),
            TypingState::Stopped | TypingState::Failed
        ) {
            return None;
        }
        Some(format!(
            "从第 {} 个{}继续（共 {}）",
            point.offset + 1,
            self.action_noun(),
            point.total
        ))
    }

    pub fn remember_resume_point(&mut self) {
        let Some(job) = &self.job else {
            self.resume_point = None;
            return;
        };
        let offset = self.engine.cursor();
        if offset == 0 || offset >= job.total {
            self.resume_point = None;
            return;
        }
        let snapshot = job.settings.to_job(&job.text, self.settings.lock_target);
        match self.engine.resume_point(&snapshot, &job.settings) {
            Some(point) => self.resume_point = Some(point),
            None => self.resume_point = None,
        }
    }

    pub fn invalidate_resume(&mut self) {
        self.resume_point = None;
    }

    // -------------------------------------------------------- 提示

    pub fn hint(&mut self, brief: &str, detail: &str) {
        self.status = brief.to_string();
        self.headline_kind = HeadlineKind::Hint;
        self.headline = detail.to_string();
    }

    fn show_info(&mut self, title: &str, message: &str) {
        self.modal = Some(Modal {
            title: title.to_string(),
            message: message.to_string(),
            kind: ModalKind::Info,
            confirm_label: "知道了",
        });
        self.modal_fresh = false;
    }

    fn show_error(&mut self, title: &str, message: &str) {
        self.modal = Some(Modal {
            title: title.to_string(),
            message: message.to_string(),
            kind: ModalKind::Error,
            confirm_label: "知道了",
        });
        self.modal_fresh = false;
    }

    pub fn report_busy(&mut self, from_hotkey: bool) {
        if self.modal_allowed(from_hotkey) {
            self.show_info("提示", "录入引擎正忙，请稍后再试。");
        } else {
            self.hint(
                "引擎正忙，未开始",
                "上一次录入还没完全停下来，请稍后再按 F6",
            );
        }
    }

    // -------------------------------------------------------- 动作

    pub fn handle_hotkey(&mut self, action: HotkeyAction) {
        match action {
            HotkeyAction::Start => {
                if self.modal.is_none() {
                    self.start_typing(true);
                }
            }
            HotkeyAction::TogglePause => self.toggle_pause(),
            HotkeyAction::Stop => self.stop_typing(),
        }
    }

    pub fn toggle_pause(&mut self) {
        match self.engine.state() {
            TypingState::Typing => {
                self.engine.pause();
            }
            TypingState::Paused => {
                self.engine.resume();
            }
            _ => {}
        }
    }

    pub fn stop_typing(&mut self) {
        self.engine.stop();
    }

    /// 开始录入（按钮或 F6）。
    pub fn start_typing(&mut self, from_hotkey: bool) {
        if self.engine.is_active() {
            self.hint("正在录入中", "当前任务还在运行，按 ESC 停止后才好重新开始");
            return;
        }
        let content = self.text.clone();
        if content.is_empty() {
            if self.modal_allowed(from_hotkey) {
                self.show_info("提示", "请先在文本框中粘贴要录入的内容。");
            } else {
                self.hint(
                    "文本为空，未开始",
                    "快捷键开始需要先在文本框中粘贴要录入的内容",
                );
            }
            return;
        }
        let chars = normalized_text(&content).chars().count();
        if chars > MAX_INPUT_CHARS {
            if self.modal_allowed(from_hotkey) {
                self.show_error(
                    "内容过长",
                    &format!(
                        "正文共 {} 字，超过单次录入上限 {} 字。\n\n请拆分文本后分多次录入。",
                        grouped(chars),
                        grouped(MAX_INPUT_CHARS)
                    ),
                );
            } else {
                self.hint(
                    "内容过长，未开始",
                    &format!(
                        "正文 {} 字，超过上限 {} 字，请拆分后再录入",
                        grouped(chars),
                        grouped(MAX_INPUT_CHARS)
                    ),
                );
            }
            return;
        }
        let settings = self.settings.typing.clone();
        let prepared = match prepare_job(&content, &settings, self.settings.lock_target) {
            Ok(p) => p,
            Err(e) => {
                let msg = e.to_string();
                if self.modal_allowed(from_hotkey) {
                    self.show_error("逐行设置", &msg);
                } else {
                    self.hint("逐行设置无效，未开始", &msg);
                }
                return;
            }
        };
        if prepared.total_actions == 0 {
            let detail = if settings.is_line_mode() {
                "没有可录入的行：空行与 # 注释都被跳过了"
            } else {
                "正文里没有可录入的内容"
            };
            if self.modal_allowed(from_hotkey) {
                self.show_info("提示", detail);
            } else {
                self.hint("没有可录入的内容，未开始", detail);
            }
            return;
        }
        self.proceed_start(content, settings, prepared, chars, from_hotkey);
    }

    fn proceed_start(
        &mut self,
        content: String,
        settings: TypingSettings,
        prepared: PreparedJob,
        chars: usize,
        from_hotkey: bool,
    ) {
        if !prepared.warnings.is_empty() {
            const LIMIT: usize = 5;
            let warnings = &prepared.warnings;
            if !self.modal_allowed(from_hotkey) {
                self.hint(
                    "标记无法识别，未开始",
                    &format!(
                        "有 {} 处标记无法识别，请切回主窗口确认后再开始",
                        warnings.len()
                    ),
                );
                return;
            }
            let mut lines = warnings
                .iter()
                .take(LIMIT)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if warnings.len() > LIMIT {
                lines.push_str(&format!("\n… 另有 {} 条", warnings.len() - LIMIT));
            }
            let message = format!(
                "有 {} 处标记无法识别，将按原样输入：\n\n{lines}\n\n仍要继续吗？",
                warnings.len()
            );
            self.pending_start = Some(PendingStart {
                content,
                settings,
                prepared,
                chars,
                from_hotkey,
            });
            self.modal = Some(Modal {
                title: "标记无法识别".to_string(),
                message,
                kind: ModalKind::ConfirmWarnings,
                confirm_label: "继续",
            });
            self.modal_fresh = false;
            return;
        }
        self.proceed_start_after_warnings(content, settings, prepared, chars, from_hotkey);
    }

    fn proceed_start_after_warnings(
        &mut self,
        content: String,
        settings: TypingSettings,
        prepared: PreparedJob,
        chars: usize,
        from_hotkey: bool,
    ) {
        if prepared.total_actions > MAX_STROKES {
            if !self.modal_allowed(from_hotkey) {
                self.hint(
                    "任务过大，未开始",
                    &format!(
                        "预计 {} 次动作，请切回主窗口确认后再开始",
                        grouped(prepared.total_actions)
                    ),
                );
                return;
            }
            let message = format!(
                "正文 {} 字 × 重复 {} 次，预计 {} 次动作。\n\n这已超过单次建议上限 {} 次，耗时可能极长，中途停止后已输入的内容无法撤回。\n\n仍要继续吗？",
                grouped(chars),
                settings.repeat,
                grouped(prepared.total_actions),
                grouped(MAX_STROKES)
            );
            self.pending_start = Some(PendingStart {
                content,
                settings,
                prepared,
                chars,
                from_hotkey,
            });
            self.modal = Some(Modal {
                title: "任务规模很大".to_string(),
                message,
                kind: ModalKind::ConfirmLarge,
                confirm_label: "仍要继续",
            });
            self.modal_fresh = false;
            return;
        }
        if !self.begin_job(
            &content,
            &settings,
            prepared.total_actions,
            0,
            false,
            &prepared,
        ) {
            self.report_busy(from_hotkey);
        }
    }

    /// 启动一轮录入；成功后才记下任务快照并清掉旧断点。
    pub(crate) fn begin_job(
        &mut self,
        content: &str,
        settings: &TypingSettings,
        total: usize,
        offset: usize,
        confirmed: bool,
        prepared: &PreparedJob,
    ) -> bool {
        let job = settings.to_job(content, self.settings.lock_target);
        let started = self.engine.start(
            job,
            &prepared.program,
            prepared.line_starts.as_deref(),
            settings.repeat,
            prepared.ends_with_newline,
            offset,
            confirmed,
        );
        if !started {
            return false;
        }
        let seconds = if prepared.program.is_empty() {
            estimate_text(content, settings).seconds
        } else {
            estimate_program(&prepared.program, settings, prepared.ends_with_newline).seconds
        };
        self.job = Some(JobSnapshot {
            text: content.to_string(),
            settings: settings.clone(),
            total,
            seconds,
        });
        self.resume_point = None;
        self.banner = None;
        true
    }

    /// 按断点继续；正文或参数变过就从开头重来。
    pub fn resume_typing(&mut self) {
        let Some(point) = self.resume_point.clone() else {
            return;
        };
        if self.engine.is_active() {
            return;
        }
        let content = self.text.clone();
        let settings = self.settings.typing.clone();
        if !point.matches(&content, &settings) {
            self.show_info(
                "提示",
                "正文或参数已经改过，无法从上次的断点继续，将从开头重新录入。",
            );
            self.after_modal = Some(AfterModal::StartFresh);
            return;
        }
        let prepared = match prepare_job(&content, &settings, self.settings.lock_target) {
            Ok(p) => p,
            Err(e) => {
                self.show_error("逐行设置", &e.to_string());
                return;
            }
        };
        if !self.begin_job(
            &content,
            &settings,
            point.total,
            point.offset,
            false,
            &prepared,
        ) {
            self.report_busy(false);
        }
    }

    /// 点击浮层的确认按钮。
    pub fn modal_accept(&mut self) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        match modal.kind {
            ModalKind::Info | ModalKind::Error => self.run_after_modal(),
            ModalKind::ConfirmWarnings => {
                if let Some(p) = self.pending_start.take() {
                    self.proceed_start_after_warnings(
                        p.content,
                        p.settings,
                        p.prepared,
                        p.chars,
                        p.from_hotkey,
                    );
                }
            }
            ModalKind::ConfirmLarge => {
                if let Some(p) = self.pending_start.take()
                    && !self.begin_job(
                        &p.content,
                        &p.settings,
                        p.prepared.total_actions,
                        0,
                        true,
                        &p.prepared,
                    )
                {
                    self.report_busy(p.from_hotkey);
                }
            }
            ModalKind::ConfirmClear => self.clear_text_now(),
        }
    }

    /// 取消 / Esc / 关闭浮层。
    pub fn modal_dismiss(&mut self) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        match modal.kind {
            ModalKind::Info | ModalKind::Error => self.run_after_modal(),
            _ => {
                self.pending_start = None;
            }
        }
    }

    fn run_after_modal(&mut self) {
        if let Some(after) = self.after_modal.take() {
            match after {
                AfterModal::StartFresh => self.start_typing(false),
            }
        }
    }

    /// 清空文本按钮：字符多时先确认。
    pub fn request_clear(&mut self) {
        if !self.can_edit() {
            return;
        }
        let len = self.text.chars().count();
        if len > CLEAR_CONFIRM_CHARS {
            self.modal = Some(Modal {
                title: "清空文本".to_string(),
                message: format!("文本框里有 {} 个字符，确定全部清空吗？", grouped(len)),
                kind: ModalKind::ConfirmClear,
                confirm_label: "清空",
            });
            self.modal_fresh = false;
        } else {
            self.clear_text_now();
        }
    }

    fn clear_text_now(&mut self) {
        if !self.can_edit() {
            return;
        }
        self.text.clear();
        self.invalidate_resume();
        self.estimate_dirty_at = Some(self.now);
        self.reset_undo = true;
    }

    /// 恢复默认设置（保留当前吉祥物选择）。
    pub fn restore_defaults(&mut self) {
        let defaults = AppSettings::default();
        self.settings.typing = defaults.typing;
        self.settings.lock_target = defaults.lock_target;
    }

    pub fn set_mascot(&mut self, kind: MascotKind) {
        self.anim.set_kind(kind, self.anim_ms);
        self.settings.mascot = kind.slug().to_string();
        self.save_debounce.mark(self.now);
    }

    /// 打开击键预览（不发送任何按键）。
    pub fn open_preview(&mut self) {
        if self.text.is_empty() {
            self.show_info("击键预览", "文本框里还没有内容。");
            return;
        }
        let settings = self.settings.typing.clone();
        match build_preview(&self.text, &settings) {
            Ok(data) => self.preview = Some(PreviewState { data }),
            Err(e) => self.show_error("击键预览", &e),
        }
    }

    /// 权限受阻横幅的「以管理员身份重启」。
    pub fn restart_admin(&mut self) {
        self.engine.stop();
        self.engine.wait_worker();
        if crate::win32_window::restart_as_admin(&[]) {
            self.requested_close = true;
        } else {
            self.banner = Some(Banner {
                kind: BannerKind::Error,
                text: "以管理员身份重启失败，请关闭本程序后右键选择「以管理员身份运行」。"
                    .to_string(),
            });
        }
    }

    pub fn dismiss_banner(&mut self) {
        self.banner = None;
    }

    /// 进度条比例（0..=1）；非活动状态返回 None。
    pub fn progress_fraction(&self) -> Option<f32> {
        if !self.engine.state().is_active() {
            return None;
        }
        let total = self.engine.total();
        if total == 0 {
            return Some(0.0);
        }
        Some((self.engine.cursor() as f32 / total as f32).clamp(0.0, 1.0))
    }

    /// 吉祥物当前心情跟随引擎状态。
    pub fn sync_mascot(&mut self, now_ms: u64) {
        let mood = Mood::from_state(self.engine.state());
        if self.anim.mood() != mood {
            self.anim.set_mood(mood, now_ms);
        }
    }

    pub fn anim_ms(&mut self, visible: bool) -> u64 {
        if visible {
            self.anim_ms = self.now_ms();
        }
        self.anim_ms
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        if self.requested_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let focused = ctx.input(|i| i.viewport().focused);
        if let Some(f) = focused {
            self.note_focus(f);
        }
        crate::ui::panels::draw(self, ui);
        crate::ui::dialogs::show(&ctx, self);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::canvas().to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.bus.close();
        self.engine.stop();
        self.engine.wait_worker();
        let _ = persist::save(&self.settings);
    }
}
