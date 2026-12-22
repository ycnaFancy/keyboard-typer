//! 键盘录入模拟器 —— 可执行入口。
//!
//! `keyboard-typer -V` / `--version` 打印版本；其它参数按用法错误处理（退出码 2）；无参数启动图形界面。

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use eframe::egui;
use keyboard_typer::app::App;
use keyboard_typer::constants::*;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app.ico");

/// 从内嵌的 ICO 里取出 256×256 PNG 帧作为窗口图标；解析失败时返回 None 由 eframe 用默认图标。
fn window_icon() -> Option<egui::IconData> {
    let data = APP_ICON_PNG;
    if data.len() < 6 || data[0] != 0 || data[1] != 0 || data[2] != 1 || data[3] != 0 {
        return None;
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > data.len() {
            break;
        }
        let width = if data[off] == 0 {
            256
        } else {
            data[off] as u32
        };
        let height = if data[off + 1] == 0 {
            256
        } else {
            data[off + 1] as u32
        };
        let size =
            u32::from_le_bytes([data[off + 8], data[off + 9], data[off + 10], data[off + 11]])
                as usize;
        let pos = u32::from_le_bytes([
            data[off + 12],
            data[off + 13],
            data[off + 14],
            data[off + 15],
        ]) as usize;
        if pos + size > data.len() || size < 8 {
            continue;
        }
        let slice = &data[pos..pos + size];
        if slice.starts_with(b"\x89PNG\r\n\x1a\n")
            && width == height
            && best.is_none_or(|(w, _)| width > w)
        {
            best = Some((width, slice));
        }
    }
    let (_, png_bytes) = best?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    if rgba.len() != (info.width * info.height * 4) as usize {
        return None;
    }
    Some(egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    })
}

fn print_usage(to_stderr: bool) {
    let text = format!(
        "{APP_NAME} {APP_VERSION} — {APP_DISPLAY_NAME}\n用法：\n  keyboard-typer            启动图形界面\n  keyboard-typer -V|--version  显示版本号\n  keyboard-typer -h|--help     显示本帮助\n"
    );
    if to_stderr {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
}

fn report_launch_error(message: &str) {
    eprintln!("{message}");
    #[cfg(windows)]
    {
        // 发布版没有控制台，用系统消息框兜底。
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        let body = HSTRING::from(message);
        let title = HSTRING::from(format!("{APP_DISPLAY_NAME} v{APP_VERSION}"));
        unsafe {
            let _ = MessageBoxW(None, &body, &title, MB_OK | MB_ICONERROR);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(arg) = args.first() {
        match arg.as_str() {
            "-V" | "--version" => {
                println!("{APP_NAME} {APP_VERSION}");
                return;
            }
            "-h" | "--help" => {
                print_usage(false);
                return;
            }
            "--smoke-exit" => {
                // 隐藏的自检开关：不创建窗口直接成功退出，供打包脚本确认二进制可加载。
                return;
            }
            other => {
                eprintln!("{APP_NAME}: 不认识的参数：{other}");
                print_usage(true);
                std::process::exit(2);
            }
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("{APP_DISPLAY_NAME} v{APP_VERSION}"))
        .with_inner_size([WINDOW_SIZE.0, WINDOW_SIZE.1])
        .with_min_inner_size([WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1])
        .with_app_id(APP_NAME);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(App::new_native(cc)))),
    );
    if let Err(err) = result {
        report_launch_error(&format!("{APP_DISPLAY_NAME}启动失败：{err}"));
        std::process::exit(1);
    }
}
