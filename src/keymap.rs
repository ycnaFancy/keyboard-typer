//! 虚拟键码表：名称 → VK、别名、以及反向显示。

use crate::constants::*;

const NAMED: &[(&str, u16)] = &[
    ("TAB", VK_TAB),
    ("ENTER", VK_RETURN),
    ("ESC", VK_ESCAPE),
    ("SPACE", 0x20),
    ("BACKSPACE", VK_BACK),
    ("DELETE", 0x2E),
    ("INSERT", 0x2D),
    ("HOME", 0x24),
    ("END", 0x23),
    ("PAGEUP", 0x21),
    ("PAGEDOWN", 0x22),
    ("UP", 0x26),
    ("DOWN", 0x28),
    ("LEFT", 0x25),
    ("RIGHT", 0x27),
    ("CTRL", VK_CONTROL),
    ("ALT", VK_MENU),
    ("SHIFT", VK_SHIFT),
    ("WIN", VK_LWIN),
    ("RWIN", 0x5C),
];

const ALIASES: &[(&str, u16)] = &[
    ("RETURN", VK_RETURN),
    ("ESCAPE", VK_ESCAPE),
    ("SPACEBAR", 0x20),
    ("BACK", VK_BACK),
    ("DEL", 0x2E),
    ("INS", 0x2D),
    ("PRIOR", 0x21),
    ("PGUP", 0x21),
    ("NEXT", 0x22),
    ("PGDN", 0x22),
    ("CONTROL", VK_CONTROL),
    ("MENU", VK_MENU),
    ("WINDOWS", VK_LWIN),
    ("LWIN", VK_LWIN),
    ("LEFTWIN", VK_LWIN),
    ("RIGHTWIN", 0x5C),
];

fn standard(name: &str) -> Option<u16> {
    if name.len() == 1 {
        let b = name.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    if let Some(rest) = name.strip_prefix('F')
        && (1..=24).contains(&rest.len())
        && !rest.starts_with('0')
        && let Ok(Ok(n)) = rest.parse::<u32>().map(u16::try_from)
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    NAMED.iter().find(|(n, _)| *n == name).map(|(_, vk)| *vk)
}

/// 归一化：转大写并去掉空格、下划线、连字符。
pub fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .flat_map(|c| c.to_uppercase())
        .collect()
}

/// 把键名解析成虚拟键码；先查标准名，再查别名。不认识返回 `None`。
pub fn resolve(name: &str) -> Option<u16> {
    let key = normalize(name);
    if key.is_empty() {
        return None;
    }
    standard(&key).or_else(|| ALIASES.iter().find(|(n, _)| *n == key).map(|(_, vk)| *vk))
}

/// 虚拟键码 → 标准名；表外的键返回 `None`。
pub fn display(vk: u16) -> Option<String> {
    if let Some((n, _)) = NAMED.iter().find(|(_, v)| *v == vk) {
        return Some((*n).to_string());
    }
    if (0x30..=0x39).contains(&vk) || (0x41..=0x5A).contains(&vk) {
        return Some(char::from_u32(vk as u32)?.to_string());
    }
    if (0x70..=0x87).contains(&vk) {
        return Some(format!("F{}", vk - 0x70 + 1));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_and_alias() {
        assert_eq!(resolve("a"), Some(0x41));
        assert_eq!(resolve(" f 12 "), Some(0x7B));
        assert_eq!(resolve("p-g_up"), Some(0x21));
        assert_eq!(resolve("escape"), Some(VK_ESCAPE));
        assert_eq!(resolve("F25"), None);
        assert_eq!(resolve(""), None);
    }
    #[test]
    fn display_roundtrip() {
        assert_eq!(display(0x70).as_deref(), Some("F1"));
        assert_eq!(display(0x23).as_deref(), Some("END"));
        assert_eq!(display(0x7A).as_deref(), Some("F11"));
        assert_eq!(display(0x20).as_deref(), Some("SPACE"));
    }
}
