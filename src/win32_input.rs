//! Win32 SendInput 封装 —— 本项目唯一注入按键的模块。
//!
//! * bypass_ime=true：KEYEVENTF_UNICODE 直接投递字符（辅助平面字符拆成代理对，一对一次批量）。
//! * bypass_ime=false：VkKeyScanW 翻译成虚拟键 + Shift，再发真实按键；Ctrl/Alt 组合或打不出时退回 Unicode。
//!
//! 投递语义：Ok(true) 全部送达；Ok(false) 一个都没进（可重试）；Err(PartialInjection) 部分送达（绝不重试）。

use crate::backend::{KeyboardBackend, PartialInjection};
use crate::constants::{VK_MODIFIER_ORDER, VK_SHIFT};
use crate::model::Modifiers;

const INPUT_KEYBOARD: u32 = 1;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;
const SHIFT_STATE_MASK: u16 = 0x07;

/// 一次 SendInput 最多投递的事件数上限（工程余量；一个组合键最多 8 个事件）。
pub const MAX_BATCH_EVENTS: usize = 64;

#[cfg(windows)]
mod imp {
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct MouseInput {
        pub dx: i32,
        pub dy: i32,
        pub mouse_data: u32,
        pub dw_flags: u32,
        pub time: u32,
        pub dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct KeybdInput {
        pub w_vk: u16,
        pub w_scan: u16,
        pub dw_flags: u32,
        pub time: u32,
        pub dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HardwareInput {
        pub u_msg: u32,
        pub w_param_l: u16,
        pub w_param_h: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union InputUnion {
        pub mi: MouseInput,
        pub ki: KeybdInput,
        pub hi: HardwareInput,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Input {
        pub input_type: u32,
        pub u: InputUnion,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
        fn VkKeyScanW(ch: u16) -> i16;
        fn GetAsyncKeyState(vk: i32) -> i16;
    }

    pub fn send_raw(events: &[Input]) -> u32 {
        if events.is_empty() {
            return 0;
        }
        unsafe {
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            )
        }
    }

    pub fn vk_key_scan(ch: u16) -> i16 {
        unsafe { VkKeyScanW(ch) }
    }

    pub fn key_down(vk: u16) -> bool {
        (unsafe { GetAsyncKeyState(vk as i32) } & 0x8000u16 as i16) != 0
    }

    #[cfg(test)]
    pub fn size_of_input() -> usize {
        std::mem::size_of::<Input>()
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn send_raw(_events: &[crate::win32_input::Input]) -> u32 {
        0
    }
    pub fn vk_key_scan(_ch: u16) -> i16 {
        -1
    }
    pub fn key_down(_vk: u16) -> bool {
        false
    }
    pub fn size_of_input() -> usize {
        40
    }
}

/// 与 Win32 INPUT 布局一致的事件（仅键盘字段被使用）。
#[cfg(windows)]
pub use imp::Input;
#[cfg(windows)]
use imp::{InputUnion, KeybdInput};

#[cfg(not(windows))]
#[repr(C)]
#[derive(Clone, Copy)]
pub union InputUnion {
    pub ki: KeybdInput,
    pub pad: [u8; 32],
}
#[cfg(not(windows))]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeybdInput {
    pub w_vk: u16,
    pub w_scan: u16,
    pub dw_flags: u32,
    pub time: u32,
    pub dw_extra_info: usize,
}
#[cfg(not(windows))]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    pub input_type: u32,
    pub u: InputUnion,
}

fn key_event(vk: u16, flags: u32) -> Input {
    let ki = KeybdInput {
        w_vk: vk,
        w_scan: 0,
        dw_flags: flags,
        time: 0,
        dw_extra_info: 0,
    };
    Input {
        input_type: INPUT_KEYBOARD,
        u: InputUnion { ki },
    }
}

fn unicode_event(unit: u16, flags: u32) -> Input {
    let ki = KeybdInput {
        w_vk: 0,
        w_scan: unit,
        dw_flags: KEYEVENTF_UNICODE | flags,
        time: 0,
        dw_extra_info: 0,
    };
    Input {
        input_type: INPUT_KEYBOARD,
        u: InputUnion { ki },
    }
}

/// 把修饰键按 Ctrl → Alt → Shift → Win 排好，不认识/重复的保持传入顺序且去重。
pub fn ordered_modifiers(mods: &[u16]) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    for &vk in VK_MODIFIER_ORDER.iter() {
        if mods.contains(&vk) {
            out.push(vk);
        }
    }
    for &vk in mods {
        if !VK_MODIFIER_ORDER.contains(&vk) && !out.contains(&vk) {
            out.push(vk);
        }
    }
    out
}

/// 一个字符对应的 UTF-16 码元：辅助平面（> U+FFFF）拆成代理对。
pub fn utf16_units(ch: char) -> Vec<u16> {
    let mut buf = [0u16; 2];
    ch.encode_utf16(&mut buf).to_vec()
}

/// 一批事件投递：0 → Ok(false)；部分 → Err(PartialInjection)；全部 → Ok(true)。
pub fn dispatch(events: &[Input]) -> Result<bool, PartialInjection> {
    let inserted = imp::send_raw(events);
    if inserted == 0 {
        return Ok(false);
    }
    if (inserted as usize) < events.len() {
        return Err(PartialInjection::new(
            inserted,
            events.len() as u32,
            "SendInput 只投递了一部分按键事件，已中止本轮以免重复输入",
        ));
    }
    Ok(true)
}

fn unicode_events(ch: char) -> Vec<Input> {
    let mut events = Vec::new();
    for unit in utf16_units(ch) {
        events.push(unicode_event(unit, 0));
        events.push(unicode_event(unit, KEYEVENTF_KEYUP));
    }
    events
}

fn combo_events(vk: u16, mods: &[u16]) -> Vec<Input> {
    let modifiers = ordered_modifiers(mods);
    let mut events = Vec::with_capacity(modifiers.len() * 2 + 2);
    for &m in &modifiers {
        events.push(key_event(m, 0));
    }
    events.push(key_event(vk, 0));
    events.push(key_event(vk, KEYEVENTF_KEYUP));
    for &m in modifiers.iter().rev() {
        events.push(key_event(m, KEYEVENTF_KEYUP));
    }
    events
}

/// 物理键路径的事件构造（不投递）：返回 None 表示应退回 Unicode 注入。
fn physical_events(ch: char, scan: i16) -> Option<Vec<Input>> {
    if scan == -1 {
        return None;
    }
    let shift_state = ((scan as u16) >> 8) & SHIFT_STATE_MASK;
    if shift_state & 0b110 != 0 {
        return None;
    }
    let vk = (scan as u16) & 0xFF;
    let mut events = Vec::with_capacity(4);
    let need_shift = shift_state & 0b001 != 0;
    if need_shift {
        events.push(key_event(VK_SHIFT, 0));
    }
    events.push(key_event(vk, 0));
    events.push(key_event(vk, KEYEVENTF_KEYUP));
    if need_shift {
        events.push(key_event(VK_SHIFT, KEYEVENTF_KEYUP));
    }
    let _ = ch;
    Some(events)
}

/// SendInput 键盘后端。
#[derive(Clone, Copy, Default)]
pub struct Win32KeyboardBackend;

impl Win32KeyboardBackend {
    pub fn new() -> Self {
        Self
    }

    pub fn is_key_down(&self, vk: u16) -> bool {
        imp::key_down(vk)
    }

    fn send_unicode(&self, ch: char) -> Result<bool, PartialInjection> {
        dispatch(&unicode_events(ch))
    }

    fn send_physical(&self, ch: char) -> Result<bool, PartialInjection> {
        // VkKeyScanW 只接受 BMP 的 UTF-16 码元；辅助平面字符直接走 Unicode。
        let Some(unit) = utf16_units(ch)
            .first()
            .copied()
            .filter(|_| ch.len_utf16() == 1)
        else {
            return self.send_unicode(ch);
        };
        let scan = imp::vk_key_scan(unit);
        match physical_events(ch, scan) {
            Some(events) => dispatch(&events),
            None => self.send_unicode(ch),
        }
    }
}

impl KeyboardBackend for Win32KeyboardBackend {
    fn send_char(&self, ch: char, bypass_ime: bool) -> Result<bool, PartialInjection> {
        if bypass_ime {
            self.send_unicode(ch)
        } else {
            self.send_physical(ch)
        }
    }

    fn send_key(&self, vk: u16, mods: &Modifiers) -> Result<bool, PartialInjection> {
        let events = combo_events(vk, mods.vks());
        dispatch(&events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN};

    #[test]
    fn utf16_splits_surrogate_pairs() {
        assert_eq!(utf16_units('A'), vec![0x41]);
        assert_eq!(utf16_units('中'), vec![0x4E2D]);
        assert_eq!(utf16_units('😀'), vec![0xD83D, 0xDE00]);
    }

    #[test]
    fn modifier_order_is_fixed_and_unknown_kept() {
        let mods = [VK_LWIN, VK_SHIFT, 0xA0, VK_MENU, VK_CONTROL, 0xA0];
        assert_eq!(
            ordered_modifiers(&mods),
            vec![VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, 0xA0]
        );
        assert!(ordered_modifiers(&[]).is_empty());
    }

    #[test]
    fn combo_event_layout_down_up_reversed() {
        let events = combo_events(0x41, &[VK_SHIFT, VK_CONTROL]);
        assert_eq!(events.len(), 6);
        let read = |e: &Input| unsafe { (e.u.ki.w_vk, e.u.ki.dw_flags) };
        assert_eq!(read(&events[0]), (VK_CONTROL, 0));
        assert_eq!(read(&events[1]), (VK_SHIFT, 0));
        assert_eq!(read(&events[2]), (0x41, 0));
        assert_eq!(read(&events[3]), (0x41, KEYEVENTF_KEYUP));
        assert_eq!(read(&events[4]), (VK_SHIFT, KEYEVENTF_KEYUP));
        assert_eq!(read(&events[5]), (VK_CONTROL, KEYEVENTF_KEYUP));
    }

    #[test]
    fn unicode_events_use_scan_code_and_keyup() {
        let events = unicode_events('中');
        assert_eq!(events.len(), 2);
        unsafe {
            assert_eq!(events[0].u.ki.w_scan, 0x4E2D);
            assert_eq!(events[0].u.ki.dw_flags, KEYEVENTF_UNICODE);
            assert_eq!(events[1].u.ki.dw_flags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
        let emoji = unicode_events('😀');
        assert_eq!(emoji.len(), 4);
    }

    #[test]
    fn empty_dispatch_is_false() {
        assert_eq!(dispatch(&[]), Ok(false));
        let _ = key_event(VK_RETURN, 0);
    }

    #[cfg(windows)]
    #[test]
    fn input_struct_size_matches_win32() {
        // x64: 40 字节；x86: 28 字节。大小算错会让 SendInput 直接失败。
        let expected = if std::mem::size_of::<usize>() == 8 {
            40
        } else {
            28
        };
        assert_eq!(imp::size_of_input(), expected);
    }

    #[test]
    fn physical_events_for_unmappable_or_ctrl_alt_return_none() {
        assert!(physical_events('a', -1).is_none());
        assert!(physical_events('a', 0x0201).is_none());
        let events = physical_events('A', 0x0141).expect("shift + key");
        assert_eq!(events.len(), 4);
        let plain = physical_events('a', 0x001F).expect("key without shift");
        assert_eq!(plain.len(), 2);
    }
}
