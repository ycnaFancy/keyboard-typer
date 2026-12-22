//! 系统层协议：键盘注入与窗口探测的抽象。
//!
//! `engine` 只认识这两个 trait；Win32 实现位于 `win32_input` / `win32_window`。
//! 测试用假实现替换，不碰真实键盘。

use crate::model::Modifiers;

/// 注入只送达了一部分事件：**绝不重试**，直接中止并说明。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialInjection {
    pub sent: u32,
    pub total: u32,
    pub description: String,
}

impl PartialInjection {
    pub fn new(sent: u32, total: u32, description: impl Into<String>) -> Self {
        Self {
            sent,
            total,
            description: description.into(),
        }
    }
}

impl std::fmt::Display for PartialInjection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}（{}/{} 个事件已送达）",
            self.description, self.sent, self.total
        )
    }
}

impl std::error::Error for PartialInjection {}

/// 键盘注入后端。
///
/// * `Ok(true)`：全部送达；
/// * `Ok(false)`：**完全没投递**，调用方可重试；
/// * `Err(PartialInjection)`：只送达一部分，必须立刻中止。
pub trait KeyboardBackend: Send + Sync {
    /// 发送一个字符。`bypass_ime=true` 走 `KEYEVENTF_UNICODE`；否则尝试 `VkKeyScanW` 虚拟键路径。
    fn send_char(&self, ch: char, bypass_ime: bool) -> Result<bool, PartialInjection>;

    /// 原子发送一个组合键：修饰键按下 → 主键 down/up → 修饰键逆序松开。
    fn send_key(&self, vk: u16, mods: &Modifiers) -> Result<bool, PartialInjection>;

    /// 单纯按一下某个虚拟键（无修饰），用于组合键拆步等场景。
    fn send_vk(&self, vk: u16) -> Result<bool, PartialInjection> {
        self.send_key(vk, &Modifiers::new())
    }
}

/// 只读窗口探测。
pub trait WindowProbe: Send + Sync {
    /// 前台窗口句柄（0 表示没有前台窗口）。
    fn foreground_window(&self) -> isize;
    /// 窗口所属进程 ID。
    fn window_process_id(&self, hwnd: isize) -> u32;
    /// 窗口标题（截断到上限）。
    fn window_title(&self, hwnd: isize) -> String;
    /// 进程完整性级别 RID：Medium=0x2000, High=0x3000, System=0x4000；拿不到 `None`。
    fn integrity_level(&self, pid: u32) -> Option<u32>;
    /// 本进程 PID。
    fn current_process_id(&self) -> u32;
}

/// 目标完整性比较结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrityRelation {
    /// 目标更高 → 拒绝开始（PrivilegeBlocked）。
    Blocked,
    /// 同级或更低 → 可以开始。
    Allowed,
    /// 任一侧拿不到 → 不阻断，照常开始。
    Unknown,
}

/// 比较目标与自身完整性：`target > self` → Blocked；任一 `None` → Unknown。
pub fn compare_integrity(target: Option<u32>, own: Option<u32>) -> IntegrityRelation {
    match (target, own) {
        (Some(t), Some(s)) => {
            if t > s {
                IntegrityRelation::Blocked
            } else {
                IntegrityRelation::Allowed
            }
        }
        _ => IntegrityRelation::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrity_rules() {
        assert_eq!(
            compare_integrity(Some(0x3000), Some(0x2000)),
            IntegrityRelation::Blocked
        );
        assert_eq!(
            compare_integrity(Some(0x2000), Some(0x2000)),
            IntegrityRelation::Allowed
        );
        assert_eq!(
            compare_integrity(Some(0x2000), Some(0x3000)),
            IntegrityRelation::Allowed
        );
        assert_eq!(
            compare_integrity(None, Some(0x2000)),
            IntegrityRelation::Unknown
        );
        assert_eq!(
            compare_integrity(Some(0x3000), None),
            IntegrityRelation::Unknown
        );
        assert_eq!(compare_integrity(None, None), IntegrityRelation::Unknown);
    }
}
