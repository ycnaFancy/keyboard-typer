//! 集中的常量：默认参数、取值范围、界面文案与虚拟键码。

pub const APP_NAME: &str = "keyboard-typer";
pub const APP_DISPLAY_NAME: &str = "键盘录入模拟器";
pub const APP_SUMMARY: &str = "把文本按设定节奏逐字输入到任意 Windows 窗口的桌面小工具";
pub const APP_AUTHOR: &str = "Biana_Zheshe";
pub const APP_COPYRIGHT_YEAR: &str = "2026";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const DEFAULT_CHAR_DELAY_MS: u32 = 50;
pub const DEFAULT_ENTER_DELAY_MS: u32 = 150;
pub const DEFAULT_REPEAT: u32 = 1;
pub const DEFAULT_COUNTDOWN_SECONDS: u32 = 5;
pub const DEFAULT_RETRIES: u32 = 2;
pub const DEFAULT_RETRY_DELAY_MS: u32 = 20;
pub const HOTKEY_POLL_INTERVAL_MS: u64 = 30;
pub const CHAR_DELAY_RANGE_MS: (u32, u32) = (0, 2000);
pub const ENTER_DELAY_RANGE_MS: (u32, u32) = (0, 5000);
pub const REPEAT_RANGE: (u32, u32) = (1, 9999);
pub const COUNTDOWN_RANGE: (u32, u32) = (0, 30);
pub const LINE_WAIT_RANGE_MS: (u32, u32) = (0, 60_000);
pub const MAX_INPUT_CHARS: usize = 200_000;
pub const MAX_STROKES: usize = 2_000_000;
pub const CLEAR_CONFIRM_CHARS: usize = 200;
pub const ESTIMATE_DEBOUNCE_MS: u64 = 250;
pub const WINDOW_TITLE_MAX_CHARS: usize = 256;

pub const WINDOW_SIZE: (f32, f32) = (700.0, 660.0);
pub const WINDOW_MIN_SIZE: (f32, f32) = (480.0, 400.0);

pub const TARGET_IS_SELF_MESSAGE: &str = "目标窗口是本程序，请先切换到目标输入框";
pub const TARGET_INTEGRITY_MESSAGE: &str = "目标以更高权限运行，请右键以管理员身份运行本程序";

pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_F6: u16 = 0x75;
pub const VK_F7: u16 = 0x76;
pub const VK_MODIFIER_ORDER: [u16; 4] = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN];

// ---------------------------------------------------------------- 「暮色 dusk」浅色调色板
pub const CANVAS: u32 = 0xFAF8FF;
pub const SURFACE: u32 = 0xFFFFFF;
pub const BORDER: u32 = 0xE3DDF5;
pub const TEXT: u32 = 0x121116;
pub const SECONDARY: u32 = 0x7A7390;
pub const MUTED: u32 = 0x9A93B5;
pub const ACCENT: u32 = 0x8A6AE6;
pub const ACCENT_STRONG: u32 = 0x5B3FC4;
pub const ACCENT_SOFT: u32 = 0xEDE7FF;
pub const SELECTION: u32 = 0xE4DAFF;
pub const DANGER: u32 = 0xC0395B;
pub const DANGER_SOFT: u32 = 0xFDECEF;
pub const SUCCESS: u32 = 0x2E7D5B;
pub const SUCCESS_SOFT: u32 = 0xE7F5EE;
pub const WARNING: u32 = 0xA15C1E;
pub const WARNING_SOFT: u32 = 0xFFF4E5;

pub const INFO_TEXT: &str = "使用说明：\n1. 在下方文本框粘贴要录入的内容（支持右键粘贴或 Ctrl+V）\n2. 点击「开始录入」，在参数区设定的倒计时内切换到目标输入框并点好光标\n3. 倒计时结束后程序自动逐字输入\n勾选「绕过输入法」可避免中文输入法拦截英文（默认开启）\n快捷键：F6 开始 / F7 暂停-继续 / ESC 停止";
pub const IDLE_HINT: &str = "倒计时结束后自动开始 · 请提前切到目标窗口";
pub const MARKER_HINT_TEMPLATE: &str = "检测到 {count} 个按键标记，当前按原样输入";
pub const PREVIEW_PARSE_OFF_NOTE: &str =
    "当前未开启「解析按键标记」：实际录入仍按原样输入，勾选后才生效。";
pub const LINE_ACTION_CHOICES: [&str; 6] = ["无", "回车", "Tab", "F5", "Esc", "End"];
