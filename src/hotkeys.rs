//! 全局热键轮询（GetAsyncKeyState + 按下沿检测），不注册系统热键、不抢别的程序。
//!
//! 只做「边沿检测 + 分发」：界面用 30ms 定时器驱动 `poll()`，测试直接手动调。

use crate::constants::{HOTKEY_POLL_INTERVAL_MS, VK_ESCAPE, VK_F6, VK_F7};

/// 热键动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    /// F6：开始录入
    Start,
    /// F7：暂停 / 继续
    TogglePause,
    /// Esc：停止
    Stop,
}

impl HotkeyAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "F6 开始",
            Self::TogglePause => "F7 暂停/继续",
            Self::Stop => "Esc 停止",
        }
    }
}

/// 一个热键：虚拟键码 + 展示名 + 触发动作。
#[derive(Clone, Debug)]
pub struct HotkeyBinding {
    pub vk: u16,
    pub label: String,
    pub action: HotkeyAction,
}

/// 默认热键表：F6 开始 / F7 暂停继续 / Esc 停止。
pub fn default_bindings() -> Vec<HotkeyBinding> {
    vec![
        HotkeyBinding {
            vk: VK_F6,
            label: "F6".to_string(),
            action: HotkeyAction::Start,
        },
        HotkeyBinding {
            vk: VK_F7,
            label: "F7".to_string(),
            action: HotkeyAction::TogglePause,
        },
        HotkeyBinding {
            vk: VK_ESCAPE,
            label: "ESC".to_string(),
            action: HotkeyAction::Stop,
        },
    ]
}

/// 轮询周期（毫秒）。
pub fn poll_interval_ms() -> u64 {
    HOTKEY_POLL_INTERVAL_MS
}

/// 对常量热键做按下沿检测；长按只触发一次。
pub struct HotkeyMonitor {
    pressed: Vec<(u16, bool)>,
    active: bool,
    error: Option<String>,
}

impl Default for HotkeyMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyMonitor {
    pub fn new() -> Self {
        Self {
            pressed: vec![(VK_F6, false), (VK_F7, false), (VK_ESCAPE, false)],
            active: true,
            error: None,
        }
    }

    /// 用当前真实键态做基线：程序启动时若 F6 已经按住，不会立刻误触发。
    ///
    /// 每个键独立采样：某一个键查询失败只把它自己当作「未按下」，不影响其余键。
    pub fn prime(&mut self) {
        for (vk, pressed) in self.pressed.iter_mut() {
            *pressed = sample_key(*vk).unwrap_or(false);
        }
        self.error = None;
    }

    /// 暂停检测（例如失焦期间），同时把基线清掉，恢复后不把旧按住当成新按下。
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            for (_, pressed) in self.pressed.iter_mut() {
                *pressed = false;
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// 最近一次查询失败的错误描述；下一次所有键都查询成功后清除。
    pub fn last_error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// 轮询一轮。每个键的查询各自隔离：失败的键按「未按下」处理，其余键照常判定，
    /// 失败信息合并成一条（去重、限频由调用方根据 last_error 的变化决定是否提示）。
    pub fn poll(&mut self) -> Vec<HotkeyAction> {
        self.poll_with(sample_key)
    }

    /// 可注入采样的轮询：sampler 返回 Err 表示该键这一轮查询失败。
    pub fn poll_with(
        &mut self,
        mut sampler: impl FnMut(u16) -> Result<bool, String>,
    ) -> Vec<HotkeyAction> {
        let mut fired = Vec::new();
        if !self.active {
            return fired;
        }
        let mut first_error: Option<String> = None;
        for (vk, pressed) in self.pressed.iter_mut() {
            let down = match sampler(*vk) {
                Ok(down) => down,
                Err(message) => {
                    if first_error.is_none() {
                        first_error = Some(message);
                    }
                    false
                }
            };
            // 基线无论这一轮查询成败都更新：失败的键视为松开，下一轮恢复后需重新按下才触发。
            let edge = down && !*pressed;
            *pressed = down;
            if edge && let Some(a) = action_for(*vk) {
                fired.push(a);
            }
        }
        self.error = first_error;
        fired
    }
}

/// 虚拟键码到热键动作。
pub fn action_for(vk: u16) -> Option<HotkeyAction> {
    match vk {
        VK_F6 => Some(HotkeyAction::Start),
        VK_F7 => Some(HotkeyAction::TogglePause),
        VK_ESCAPE => Some(HotkeyAction::Stop),
        _ => None,
    }
}

/// 查询单个键的按下状态；失败时返回描述而不是 panic。
#[cfg(windows)]
pub fn sample_key(vk: u16) -> Result<bool, String> {
    let state = unsafe { GetAsyncKeyState(vk as i32) };
    Ok((state & 0x8000u16 as i16) != 0)
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(vk: i32) -> i16;
}

#[cfg(not(windows))]
pub fn sample_key(_vk: u16) -> Result<bool, String> {
    Ok(false)
}

/// 可注入键态的轮询器：纯逻辑测试用，不碰真实键盘。
pub struct EdgeDetector {
    keys: Vec<(u16, bool)>,
}

impl EdgeDetector {
    pub fn new(vks: &[u16]) -> Self {
        Self {
            keys: vks.iter().map(|&vk| (vk, false)).collect(),
        }
    }

    /// 喂入一轮键态，返回本轮刚按下的键。
    pub fn feed(&mut self, is_down: impl Fn(u16) -> bool) -> Vec<u16> {
        let mut fired = Vec::new();
        for (vk, pressed) in self.keys.iter_mut() {
            let down = is_down(*vk);
            if down && !*pressed {
                fired.push(*vk);
            }
            *pressed = down;
        }
        fired
    }

    pub fn reset(&mut self) {
        for (_, pressed) in self.keys.iter_mut() {
            *pressed = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_detector_fires_once_per_press() {
        let mut d = EdgeDetector::new(&[VK_F6, VK_F7, VK_ESCAPE]);
        // 第一轮 F6 按住：触发一次
        assert_eq!(d.feed(|vk| vk == VK_F6), vec![VK_F6]);
        // 长按不重复
        assert_eq!(d.feed(|vk| vk == VK_F6), Vec::<u16>::new());
        // 松开
        assert_eq!(d.feed(|_| false), Vec::<u16>::new());
        // 再按再触发
        assert_eq!(d.feed(|vk| vk == VK_F6), vec![VK_F6]);
        // 多键同时只报新按下的那个
        let mut d2 = EdgeDetector::new(&[VK_F6, VK_F7]);
        assert_eq!(d2.feed(|_| true), vec![VK_F6, VK_F7]);
        assert_eq!(d2.feed(|_| true), Vec::<u16>::new());
    }

    #[test]
    fn reset_clears_history() {
        let mut d = EdgeDetector::new(&[VK_ESCAPE]);
        assert_eq!(d.feed(|_| true), vec![VK_ESCAPE]);
        d.reset();
        assert_eq!(d.feed(|_| true), vec![VK_ESCAPE]);
    }

    #[test]
    fn bindings_map_to_actions() {
        let bindings = default_bindings();
        assert_eq!(bindings.len(), 3);
        assert_eq!(bindings[0].action, HotkeyAction::Start);
        assert_eq!(bindings[1].action, HotkeyAction::TogglePause);
        assert_eq!(bindings[2].action, HotkeyAction::Stop);
        assert_eq!(poll_interval_ms(), 30);
    }
}
