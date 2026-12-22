//! 线程安全事件总线（替代 Python 版的 EventPump）。
//!
//! 一个互斥锁同时保护 `closed` 与队列，杜绝「close 与 put 竞态残留垃圾」；
//! 进度事件只保留最新一份，遇到非进度事件时先把它降到队尾，保证：
//! * 非进度事件严格保序；
//! * 进度事件只留最新，且在下一个非进度事件之前 / drain 末尾必达；
//! * close 之后 push 为空操作、drain 返回空；
//! * drain 只在锁内取批、锁外分发，天然防重入。

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::engine::TypingState;

/// 队列硬上限（远大于单次 drain 的批量，防止异常风暴吃光内存）。
pub const EVENT_QUEUE_LIMIT: usize = 4096;
/// 每次 drain 默认最多取出的事件数。
pub const EVENT_DRAIN_BATCH: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    State(TypingState),
    Countdown(u32),
    Progress { index: usize, total: usize },
    Line { current: usize, total: usize },
    Error(String),
    TargetLost(String),
    PrivilegeBlocked(String),
}

#[derive(Default)]
struct Inner {
    closed: bool,
    queue: VecDeque<Event>,
    latest_progress: Option<(usize, usize)>,
}

pub struct EventBus {
    inner: Mutex<Inner>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
        }
    }

    /// 锁中毒时恢复内部数据而不是 panic：事件总线出错不得中断录入。
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// 推入一个非进度事件；先在同一把锁内把挂起的进度降到队列里。
    pub fn push(&self, event: Event) {
        if let Event::Progress { index, total } = event {
            self.push_progress(index, total);
            return;
        }
        let mut inner = self.lock();
        if inner.closed {
            return;
        }
        inner.flush_progress();
        if inner.queue.len() >= EVENT_QUEUE_LIMIT {
            inner.queue.pop_front();
        }
        inner.queue.push_back(event);
    }

    /// 进度事件只更新「最新槽」，不逐个入队。
    pub fn push_progress(&self, index: usize, total: usize) {
        let mut inner = self.lock();
        if inner.closed {
            return;
        }
        inner.latest_progress = Some((index, total));
    }

    /// 锁内取一批事件（最多 `max` 个），锁外由调用方分发。
    pub fn drain(&self, max: usize) -> Vec<Event> {
        let mut out = Vec::new();
        if max == 0 {
            return out;
        }
        let mut inner = self.lock();
        if inner.closed {
            return out;
        }
        while out.len() < max {
            if let Some(ev) = inner.queue.pop_front() {
                out.push(ev);
            } else {
                break;
            }
        }
        if out.len() < max && inner.queue.is_empty() {
            inner.flush_progress();
            while out.len() < max {
                match inner.queue.pop_front() {
                    Some(ev) => out.push(ev),
                    None => break,
                }
            }
        }
        out
    }

    /// 关闭总线：之后 push 为空操作，drain 返回空，未取走的残留被清空。
    pub fn close(&self) {
        let mut inner = self.lock();
        inner.closed = true;
        inner.queue.clear();
        inner.latest_progress = None;
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// 当前排队（不含挂起进度）的事件数；测试用。
    pub fn queued(&self) -> usize {
        let inner = self.lock();
        inner.queue.len() + usize::from(inner.latest_progress.is_some())
    }
}

impl Inner {
    fn flush_progress(&mut self) {
        if let Some((index, total)) = self.latest_progress.take() {
            if self.queue.len() >= EVENT_QUEUE_LIMIT {
                self.queue.pop_front();
            }
            self.queue.push_back(Event::Progress { index, total });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn progress_only_keeps_latest_and_flushes_before_non_progress() {
        let bus = EventBus::new();
        bus.push_progress(1, 100);
        bus.push_progress(2, 100);
        bus.push_progress(3, 100);
        assert_eq!(bus.queued(), 1);
        bus.push(Event::State(TypingState::Finished));
        let batch = bus.drain(256);
        assert_eq!(
            batch,
            vec![
                Event::Progress {
                    index: 3,
                    total: 100
                },
                Event::State(TypingState::Finished)
            ]
        );
    }

    #[test]
    fn tail_progress_delivered_on_drain() {
        let bus = EventBus::new();
        bus.push(Event::State(TypingState::Typing));
        bus.push_progress(5, 10);
        let batch = bus.drain(256);
        assert_eq!(
            batch,
            vec![
                Event::State(TypingState::Typing),
                Event::Progress {
                    index: 5,
                    total: 10
                }
            ]
        );
        assert_eq!(bus.drain(256), Vec::<Event>::new());
    }

    #[test]
    fn non_progress_events_keep_order() {
        let bus = EventBus::new();
        bus.push(Event::Countdown(3));
        bus.push(Event::Countdown(2));
        bus.push(Event::Countdown(1));
        let batch = bus.drain(256);
        assert_eq!(
            batch,
            vec![
                Event::Countdown(3),
                Event::Countdown(2),
                Event::Countdown(1)
            ]
        );
    }

    #[test]
    fn drain_respects_batch_limit_and_keeps_rest() {
        let bus = EventBus::new();
        for i in 0..10u32 {
            bus.push(Event::Countdown(i));
        }
        let first = bus.drain(4);
        assert_eq!(first.len(), 4);
        let rest = bus.drain(256);
        assert_eq!(rest.len(), 6);
        assert_eq!(bus.queued(), 0);
    }

    #[test]
    fn close_makes_push_noop_and_drain_empty() {
        let bus = EventBus::new();
        bus.push(Event::Countdown(1));
        bus.push_progress(1, 2);
        bus.close();
        bus.push(Event::Error("x".into()));
        bus.push_progress(2, 2);
        assert!(bus.drain(256).is_empty());
        assert!(bus.is_closed());
        assert_eq!(bus.queued(), 0);
    }

    #[test]
    fn queue_is_bounded_dropping_oldest() {
        let bus = EventBus::new();
        for i in 0..(EVENT_QUEUE_LIMIT as u32 + 50) {
            bus.push(Event::Countdown(i));
        }
        assert_eq!(bus.queued(), EVENT_QUEUE_LIMIT);
        let first = bus.drain(1);
        assert_eq!(first, vec![Event::Countdown(50)]);
    }

    #[test]
    fn concurrent_push_and_close_leaves_nothing_behind() {
        let bus = Arc::new(EventBus::new());
        let mut handles = Vec::new();
        for _ in 0..8 {
            let b = Arc::clone(&bus);
            handles.push(thread::spawn(move || {
                for i in 0..500 {
                    b.push(Event::Progress {
                        index: i,
                        total: 500,
                    });
                    b.push(Event::Countdown(i as u32));
                }
            }));
        }
        thread::sleep(std::time::Duration::from_millis(2));
        bus.close();
        for h in handles {
            h.join().unwrap();
        }
        assert!(bus.drain(EVENT_DRAIN_BATCH).is_empty());
        assert_eq!(bus.queued(), 0);
    }
}
