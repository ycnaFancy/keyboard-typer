//! 录入引擎：工作线程 + 状态机 + 节奏控制。
//!
//! 线程模型：唯一的工作线程 `typing-worker` 写状态/游标/计数；UI 只读原子快照并从
//! `EventBus` 收事件。控制（停止/暂停）通过 `Mutex<Ctrl> + Condvar` 下发。

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::{IntegrityRelation, KeyboardBackend, WindowProbe, compare_integrity};
use crate::constants::*;
use crate::events::{Event, EventBus};
use crate::model::{Modifiers, Step, TypingJob};
use crate::settings::ResumePoint;

/// 引擎状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TypingState {
    Idle = 0,
    Countdown = 1,
    Typing = 2,
    Paused = 3,
    Stopped = 4,
    Finished = 5,
    Failed = 6,
}

impl TypingState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Idle,
            1 => Self::Countdown,
            2 => Self::Typing,
            3 => Self::Paused,
            4 => Self::Stopped,
            5 => Self::Finished,
            6 => Self::Failed,
            _ => Self::Failed,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Countdown | Self::Typing | Self::Paused)
    }

    /// 文本编辑区可写的唯一判据：非活动状态。
    pub fn can_edit(self) -> bool {
        !self.is_active()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "空闲",
            Self::Countdown => "倒计时",
            Self::Typing => "录入中",
            Self::Paused => "已暂停",
            Self::Stopped => "已停止",
            Self::Finished => "已完成",
            Self::Failed => "出错",
        }
    }
}

#[derive(Debug, Default)]
struct Ctrl {
    stop: bool,
    paused: bool,
}

struct EngineInner {
    ctrl: Mutex<Ctrl>,
    cv: Condvar,
    state: AtomicU8,
    cursor: AtomicUsize,
    sent: AtomicU64,
    failed: AtomicU64,
    total: AtomicUsize,
    active: AtomicBool,
    /// 本轮锁定目标的 PID（0 = 不锁定）。
    target_pid: AtomicU64,
    /// 失焦提示只发一次。
    lost_notified: AtomicBool,
}

/// 引擎配置：可调延迟分片（毫秒，测试用极短间隔）。
#[derive(Clone, Debug)]
pub struct EngineConfig {
    slice_ms: u64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self { slice_ms: 20 }
    }
}

/// 录入引擎：可在同一实例上复用多轮。
pub struct Engine {
    inner: Arc<EngineInner>,
    bus: Arc<EventBus>,
    backend: Arc<dyn KeyboardBackend>,
    probe: Arc<dyn WindowProbe>,
    worker: Mutex<Option<JoinHandle<()>>>,
    config: EngineConfig,
    own_pid: u32,
}

impl Engine {
    pub fn new(
        bus: Arc<EventBus>,
        backend: Arc<dyn KeyboardBackend>,
        probe: Arc<dyn WindowProbe>,
    ) -> Self {
        Self::with_config(bus, backend, probe, EngineConfig::default())
    }

    pub fn with_config(
        bus: Arc<EventBus>,
        backend: Arc<dyn KeyboardBackend>,
        probe: Arc<dyn WindowProbe>,
        config: EngineConfig,
    ) -> Self {
        let own_pid = probe.current_process_id();
        Self {
            inner: Arc::new(EngineInner {
                ctrl: Mutex::new(Ctrl::default()),
                cv: Condvar::new(),
                state: AtomicU8::new(TypingState::Idle as u8),
                cursor: AtomicUsize::new(0),
                sent: AtomicU64::new(0),
                failed: AtomicU64::new(0),
                total: AtomicUsize::new(0),
                active: AtomicBool::new(false),
                target_pid: AtomicU64::new(0),
                lost_notified: AtomicBool::new(false),
            }),
            bus,
            backend,
            probe,
            worker: Mutex::new(None),
            config,
            own_pid,
        }
    }

    // ------------------------------------------------------------ 只读快照

    pub fn state(&self) -> TypingState {
        TypingState::from_u8(self.inner.state.load(Ordering::Acquire))
    }

    /// 绝对动作下标：已发送的动作数 = 下一个待发动作的位置（0 基）。
    pub fn cursor(&self) -> usize {
        self.inner.cursor.load(Ordering::Acquire)
    }

    /// 本轮已发送动作数。
    pub fn sent_count(&self) -> u64 {
        self.inner.sent.load(Ordering::Acquire)
    }

    /// 本轮被拦截（重试后仍未送达或部分送达）的按键数。
    pub fn failed_count(&self) -> u64 {
        self.inner.failed.load(Ordering::Acquire)
    }

    pub fn total(&self) -> usize {
        self.inner.total.load(Ordering::Acquire)
    }

    pub fn is_active(&self) -> bool {
        self.inner.active.load(Ordering::Acquire)
    }

    /// 等待工作线程结束（提权重启前、关闭时、重启任务前）。
    pub fn wait_worker(&self) {
        loop {
            let handle = {
                let mut guard = self.worker.lock().unwrap_or_else(|p| p.into_inner());
                guard.take()
            };
            match handle {
                Some(h) => {
                    let _ = h.join();
                }
                None => return,
            }
        }
    }

    // ------------------------------------------------------------ 控制

    fn set_state(&self, state: TypingState) {
        self.inner.state.store(state as u8, Ordering::Release);
    }

    /// 停止：置位并唤醒所有等待；活动态立刻进入 Stopped。
    pub fn stop(&self) {
        {
            let mut ctrl = self.inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
            ctrl.stop = true;
        }
        self.inner.cv.notify_all();
        let s = self.state();
        if s.is_active() {
            self.set_state(TypingState::Stopped);
            self.bus.push(Event::State(TypingState::Stopped));
        }
    }

    /// 暂停：只在 Typing 生效。
    pub fn pause(&self) -> bool {
        if self.state() != TypingState::Typing {
            return false;
        }
        {
            let mut ctrl = self.inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
            if ctrl.stop || ctrl.paused {
                return false;
            }
            ctrl.paused = true;
        }
        self.set_state(TypingState::Paused);
        self.bus.push(Event::State(TypingState::Paused));
        true
    }

    /// 继续：只在 Paused 生效；锁定目标时先再校验 PID，没切回保持暂停并再提示。
    pub fn resume(&self) -> bool {
        if self.state() != TypingState::Paused {
            return false;
        }
        let target_pid = self.inner.target_pid.load(Ordering::Acquire) as u32;
        if target_pid != 0 {
            let hwnd = self.probe.foreground_window();
            let pid = self.probe.window_process_id(hwnd);
            let ok = if pid == target_pid {
                true
            } else {
                // 正停在本程序（主窗口在前台）：允许从“回到本程序”恢复；
                // 其它程序：拒绝并再次提示。
                pid == self.own_pid
            };
            if !ok {
                let title = self.probe.window_title(hwnd);
                let lost = if title.is_empty() {
                    "未知窗口".to_string()
                } else {
                    title
                };
                self.bus.push(Event::TargetLost(lost));
                return false;
            }
        }
        {
            let mut ctrl = self.inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
            if ctrl.stop {
                return false;
            }
            ctrl.paused = false;
        }
        self.inner.lost_notified.store(false, Ordering::Release);
        self.set_state(TypingState::Typing);
        self.bus.push(Event::State(TypingState::Typing));
        self.inner.cv.notify_all();
        true
    }

    // ------------------------------------------------------------ 启动

    /// 校验并启动一轮录入。
    ///
    /// * `program`：单轮动作程序；空表示纯文本逐字路径（按 `job.text`）。
    /// * `line_starts`：逐行模式每行首个动作在 `program`（Step 下标）中的位置。
    /// * `repeat`：轮次；`ends_with_newline`：轮次间是否不补分隔回车。
    /// * `offset`：续录起点（绝对动作下标）。
    /// * `confirmed`：超过 `MAX_STROKES` 时必须是用户已确认。
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        job: TypingJob,
        program: &[Step],
        line_starts: Option<&[usize]>,
        repeat: u32,
        ends_with_newline: bool,
        offset: usize,
        confirmed: bool,
    ) -> bool {
        if self.is_active() {
            return false;
        }
        self.wait_worker();

        let normalized = crate::model::normalized_text(&job.text);
        if normalized.chars().count() > MAX_INPUT_CHARS {
            self.fail_now("正文超过上限");
            return false;
        }
        let repeat = repeat.max(1);
        let computed_total = if program.is_empty() {
            crate::model::count_strokes(&normalized, repeat)
        } else {
            crate::model::count_repeated(program, repeat, ends_with_newline)
        };
        if computed_total == 0 {
            self.fail_now("没有可录入的内容");
            return false;
        }
        if computed_total > MAX_STROKES && !confirmed {
            self.fail_now("击键总数超过上限且未经确认");
            return false;
        }
        if offset >= computed_total {
            return false;
        }

        {
            let mut ctrl = self.inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
            ctrl.stop = false;
            ctrl.paused = false;
        }
        self.inner.cursor.store(offset, Ordering::Release);
        self.inner.sent.store(0, Ordering::Release);
        self.inner.failed.store(0, Ordering::Release);
        self.inner.total.store(computed_total, Ordering::Release);
        self.inner.target_pid.store(0, Ordering::Release);
        self.inner.lost_notified.store(false, Ordering::Release);
        self.inner.active.store(true, Ordering::Release);
        self.set_state(TypingState::Countdown);
        self.bus.push(Event::State(TypingState::Countdown));

        let inner = Arc::clone(&self.inner);
        let bus = Arc::clone(&self.bus);
        let backend = Arc::clone(&self.backend);
        let probe = Arc::clone(&self.probe);
        let slice_ms = self.config.slice_ms.max(1);
        let own_pid = self.own_pid;
        let program_owned: Vec<Step> = program.to_vec();
        let line_starts_owned: Option<Vec<usize>> = line_starts.map(|s| s.to_vec());
        let job_owned = TypingJob {
            text: normalized,
            ..job
        };

        let handle = thread::Builder::new()
            .name("typing-worker".to_string())
            .spawn(move || {
                run_worker(
                    &inner,
                    &bus,
                    backend.as_ref(),
                    probe.as_ref(),
                    &job_owned,
                    &program_owned,
                    line_starts_owned.as_deref(),
                    repeat,
                    ends_with_newline,
                    offset,
                    slice_ms,
                    own_pid,
                );
            })
            .ok();
        match handle {
            Some(h) => {
                let mut guard = self.worker.lock().unwrap_or_else(|p| p.into_inner());
                *guard = Some(h);
                true
            }
            None => {
                self.inner.active.store(false, Ordering::Release);
                self.fail_now("无法创建录入线程");
                false
            }
        }
    }

    fn fail_now(&self, message: &str) {
        self.set_state(TypingState::Failed);
        self.bus.push(Event::State(TypingState::Failed));
        self.bus.push(Event::Error(message.to_string()));
    }

    /// 生成当前状态对应的断点（仅 Stopped/Failed 且 0 < cursor < total）。
    pub fn resume_point(
        &self,
        job: &TypingJob,
        settings: &crate::settings::TypingSettings,
    ) -> Option<ResumePoint> {
        let state = self.state();
        if !matches!(state, TypingState::Stopped | TypingState::Failed) {
            return None;
        }
        let cursor = self.cursor();
        let total = self.total();
        if cursor == 0 || cursor >= total {
            return None;
        }
        Some(ResumePoint {
            text: job.text.clone(),
            settings: crate::settings::ResumeSettings::from_settings(settings),
            offset: cursor,
            total,
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        {
            let mut ctrl = self.inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
            ctrl.stop = true;
        }
        self.inner.cv.notify_all();
        if let Some(handle) = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

/// 可中断的节奏等待：每片检查 stop/paused；暂停期间冻结剩余时间。
/// 返回 false 表示被停止。
fn paced_delay(inner: &EngineInner, ms: u64, slice_ms: u64) -> bool {
    let mut remaining = ms;
    if remaining == 0 {
        let ctrl = inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
        return !ctrl.stop;
    }
    while remaining > 0 {
        let ctrl = inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
        if ctrl.stop {
            return false;
        }
        if ctrl.paused {
            // 暂停：阻塞等待通知，不计时。
            let _ctrl = inner.cv.wait(ctrl).unwrap_or_else(|p| p.into_inner());
            continue;
        }
        let chunk = remaining.min(slice_ms.max(1));
        let before = Instant::now();
        let (ctrl2, _) = inner
            .cv
            .wait_timeout(ctrl, Duration::from_millis(chunk))
            .unwrap_or_else(|p| p.into_inner());
        if ctrl2.stop {
            return false;
        }
        remaining = remaining.saturating_sub(before.elapsed().as_millis() as u64);
    }
    true
}

/// 等待暂停解除；返回 false 表示被停止。
fn wait_while_paused(inner: &EngineInner) -> bool {
    let mut ctrl = inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
    loop {
        if ctrl.stop {
            return false;
        }
        if !ctrl.paused {
            return true;
        }
        ctrl = inner.cv.wait(ctrl).unwrap_or_else(|p| p.into_inner());
    }
}

/// 把一个程序 Step 展开成最小动作序列。
fn expand_step(step: Step) -> Vec<Step> {
    match step {
        Step::Text(text) => text.chars().map(|c| Step::Text(c.to_string())).collect(),
        Step::Key { vk, mods, repeat } => (0..repeat.max(1))
            .map(|_| Step::Key {
                vk,
                mods: mods.clone(),
                repeat: 1,
            })
            .collect(),
        Step::Wait { ms } => vec![Step::Wait { ms }],
    }
}

enum Outcome {
    Stopped,
    Failed(String),
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    inner: &Arc<EngineInner>,
    bus: &Arc<EventBus>,
    backend: &dyn KeyboardBackend,
    probe: &dyn WindowProbe,
    job: &TypingJob,
    program: &[Step],
    line_starts: Option<&[usize]>,
    repeat: u32,
    ends_with_newline: bool,
    offset: usize,
    slice_ms: u64,
    own_pid: u32,
) {
    // ---- 倒计时
    if job.countdown_s > 0 {
        for remaining in (1..=job.countdown_s).rev() {
            bus.push(Event::Countdown(remaining));
            if !paced_delay(inner, 1000, slice_ms) {
                settle(inner, bus, TypingState::Stopped, None);
                return;
            }
        }
        bus.push(Event::Countdown(0));
    }

    // ---- 目标窗口采样
    if job.lock_target {
        let hwnd = probe.foreground_window();
        let pid = probe.window_process_id(hwnd);
        if pid == own_pid {
            settle(
                inner,
                bus,
                TypingState::Failed,
                Some(TARGET_IS_SELF_MESSAGE.to_string()),
            );
            return;
        }
        let relation =
            compare_integrity(probe.integrity_level(pid), probe.integrity_level(own_pid));
        if relation == IntegrityRelation::Blocked {
            bus.push(Event::PrivilegeBlocked(
                TARGET_INTEGRITY_MESSAGE.to_string(),
            ));
            settle(inner, bus, TypingState::Failed, None);
            return;
        }
        inner.target_pid.store(pid as u64, Ordering::Release);
    }

    inner
        .state
        .store(TypingState::Typing as u8, Ordering::Release);
    bus.push(Event::State(TypingState::Typing));

    let lock_target = job.lock_target;
    let target_pid = inner.target_pid.load(Ordering::Acquire) as u32;
    let total = inner.total.load(Ordering::Acquire);

    // ---- 行号映射：把 line_starts（Step 下标）换成「单轮动作偏移」
    let line_offsets: Option<Vec<usize>> = line_starts.map(|starts| {
        starts
            .iter()
            .map(|&step_index| {
                program[..step_index.min(program.len())]
                    .iter()
                    .map(Step::action_count)
                    .sum()
            })
            .collect()
    });
    let round_actions: usize = program.iter().map(Step::action_count).sum::<usize>().max(1);
    let separator = !ends_with_newline && !program.is_empty();
    let round_span = round_actions + usize::from(separator);
    let line_of = |absolute: usize| -> Option<(usize, usize)> {
        let starts = line_offsets.as_ref()?;
        if starts.is_empty() {
            return None;
        }
        let rem = absolute % round_span;
        let mut current = 0usize;
        for (i, &start) in starts.iter().enumerate() {
            if rem >= start {
                current = i;
            } else {
                break;
            }
        }
        Some((current + 1, starts.len()))
    };

    // ---- 构造惰性最小动作流
    let text_mode = program.is_empty();
    let mut outcome: Option<Outcome> = None;

    if text_mode {
        let chars: Vec<char> = job.text.chars().collect();
        let len = chars.len();
        'rounds: for round_u in 0..repeat {
            let round = round_u as usize;
            if round > 0 && !ends_with_newline {
                let absolute = round * (len + 1);
                if absolute >= offset {
                    match send_one(
                        inner,
                        bus,
                        backend,
                        probe,
                        job,
                        own_pid,
                        target_pid,
                        lock_target,
                        slice_ms,
                        absolute,
                        total,
                        Step::Key {
                            vk: VK_RETURN,
                            mods: Modifiers::new(),
                            repeat: 1,
                        },
                        None,
                    ) {
                        Ok(()) => {}
                        Err(o) => {
                            outcome = Some(o);
                            break 'rounds;
                        }
                    }
                }
            }
            let base = round * (len + usize::from(!ends_with_newline));
            for (i, &ch) in chars.iter().enumerate() {
                let absolute = base
                    + i
                    + if round > 0 && !ends_with_newline {
                        1
                    } else {
                        0
                    };
                if absolute < offset {
                    continue;
                }
                let step = if ch == '\n' {
                    Step::Key {
                        vk: VK_RETURN,
                        mods: Modifiers::new(),
                        repeat: 1,
                    }
                } else {
                    Step::Text(ch.to_string())
                };
                match send_one(
                    inner,
                    bus,
                    backend,
                    probe,
                    job,
                    own_pid,
                    target_pid,
                    lock_target,
                    slice_ms,
                    absolute,
                    total,
                    step,
                    None,
                ) {
                    Ok(()) => {}
                    Err(o) => {
                        outcome = Some(o);
                        break 'rounds;
                    }
                }
            }
        }
    } else {
        let stream = crate::model::iter_repeated(program, repeat, ends_with_newline)
            .flat_map(|step| expand_step(step.into_owned()).into_iter());
        for (absolute, step) in stream.enumerate() {
            if absolute < offset {
                continue;
            }
            match send_one(
                inner,
                bus,
                backend,
                probe,
                job,
                own_pid,
                target_pid,
                lock_target,
                slice_ms,
                absolute,
                total,
                step,
                line_of(absolute),
            ) {
                Ok(()) => {}
                Err(o) => {
                    outcome = Some(o);
                    break;
                }
            }
        }
    }

    match outcome {
        Some(Outcome::Stopped) | None => settle(inner, bus, TypingState::Finished, None),
        Some(Outcome::Failed(message)) => settle(inner, bus, TypingState::Failed, Some(message)),
    }
}

/// 收尾：写终态并关掉 active；stop() 已先写的 Stopped 不会被覆盖。
fn settle(
    inner: &Arc<EngineInner>,
    bus: &Arc<EventBus>,
    terminal: TypingState,
    error: Option<String>,
) {
    let current = TypingState::from_u8(inner.state.load(Ordering::Acquire));
    if terminal == TypingState::Failed {
        // 停止优先：若已因 stop 进入 Stopped 且不是发送错误，保留 Stopped。
        if current != TypingState::Stopped {
            inner
                .state
                .store(TypingState::Failed as u8, Ordering::Release);
            bus.push(Event::State(TypingState::Failed));
            if let Some(message) = error {
                bus.push(Event::Error(message));
            }
        }
    } else if current.is_active() {
        inner.state.store(terminal as u8, Ordering::Release);
        bus.push(Event::State(terminal));
    }
    inner.active.store(false, Ordering::Release);
}

/// 发送一个最小动作：暂停等待 → 切窗检查 → 投递（仅完全未送达重试）→ 推进游标并发事件 → 节奏等待。
#[allow(clippy::too_many_arguments)]
fn send_one(
    inner: &Arc<EngineInner>,
    bus: &Arc<EventBus>,
    backend: &dyn KeyboardBackend,
    probe: &dyn WindowProbe,
    job: &TypingJob,
    own_pid: u32,
    target_pid: u32,
    lock_target: bool,
    slice_ms: u64,
    absolute: usize,
    total: usize,
    step: Step,
    line: Option<(usize, usize)>,
) -> Result<(), Outcome> {
    // 1) 暂停中等待解除（stop 可唤醒）
    if !wait_while_paused(inner) {
        return Err(Outcome::Stopped);
    }

    // 2) 锁定目标：比对前台 PID；失焦 → 自动暂停并只提示一次
    if lock_target && target_pid != 0 {
        let hwnd = probe.foreground_window();
        let pid = probe.window_process_id(hwnd);
        if pid != target_pid {
            {
                let mut ctrl = inner.ctrl.lock().unwrap_or_else(|p| p.into_inner());
                if ctrl.stop {
                    return Err(Outcome::Stopped);
                }
                ctrl.paused = true;
            }
            inner
                .state
                .store(TypingState::Paused as u8, Ordering::Release);
            bus.push(Event::State(TypingState::Paused));
            if !inner.lost_notified.swap(true, Ordering::AcqRel) {
                let title = if pid == own_pid {
                    "本程序".to_string()
                } else {
                    let t = probe.window_title(hwnd);
                    if t.is_empty() {
                        "未知窗口".to_string()
                    } else {
                        t
                    }
                };
                bus.push(Event::TargetLost(title));
            }
            // 等 resume() 把暂停解除（resume 内部会再校验 PID）。
            if !wait_while_paused(inner) {
                return Err(Outcome::Stopped);
            }
        }
    }

    // 3) 投递

    let delay_ms: u64 = match &step {
        Step::Text(t) => {
            let ch = t.chars().next().unwrap_or('\u{FFFD}');
            let mut attempts = 0u32;
            loop {
                match backend.send_char(ch, job.bypass_ime) {
                    Ok(true) => break,
                    Ok(false) => {
                        if attempts < DEFAULT_RETRIES {
                            attempts += 1;
                            if !paced_delay(inner, DEFAULT_RETRY_DELAY_MS as u64, slice_ms) {
                                return Err(Outcome::Stopped);
                            }
                            continue;
                        }
                        inner.failed.fetch_add(1, Ordering::AcqRel);
                        return Err(Outcome::Failed(format!(
                            "字符 {ch:?} 重试 {DEFAULT_RETRIES} 次后仍未投递"
                        )));
                    }
                    Err(partial) => {
                        inner.failed.fetch_add(1, Ordering::AcqRel);
                        return Err(Outcome::Failed(format!("部分投递：{partial}")));
                    }
                }
            }
            job.char_delay_ms as u64
        }
        Step::Key { vk, mods, .. } => {
            let mut attempts = 0u32;
            loop {
                match backend.send_key(*vk, mods) {
                    Ok(true) => break,
                    Ok(false) => {
                        if attempts < DEFAULT_RETRIES {
                            attempts += 1;
                            if !paced_delay(inner, DEFAULT_RETRY_DELAY_MS as u64, slice_ms) {
                                return Err(Outcome::Stopped);
                            }
                            continue;
                        }
                        inner.failed.fetch_add(1, Ordering::AcqRel);
                        return Err(Outcome::Failed(format!(
                            "按键 VK_{vk:02X} 重试 {DEFAULT_RETRIES} 次后仍未投递"
                        )));
                    }
                    Err(partial) => {
                        inner.failed.fetch_add(1, Ordering::AcqRel);
                        return Err(Outcome::Failed(format!("部分投递：{partial}")));
                    }
                }
            }
            if *vk == VK_RETURN {
                job.enter_delay_ms as u64
            } else {
                job.char_delay_ms as u64
            }
        }
        Step::Wait { ms } => *ms as u64,
    };

    // 4) 游标先推进再发事件（绝对位置）
    let next = inner.cursor.fetch_add(1, Ordering::AcqRel) + 1;
    inner.sent.fetch_add(1, Ordering::AcqRel);
    bus.push_progress(next.min(total), total);
    let _ = absolute;
    if let Some((current, line_total)) = line {
        bus.push(Event::Line {
            current,
            total: line_total,
        });
    }

    // 5) 节奏等待（暂停冻结；stop 立即返回）
    if delay_ms > 0 && !paced_delay(inner, delay_ms, slice_ms) {
        return Err(Outcome::Stopped);
    }
    Ok(())
}
