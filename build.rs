//! 构建脚本：Windows 下把图标与版本资源嵌入 exe（winresource）；其它平台跳过。
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("CompanyName", "Biana_Zheshe");
        res.set("FileDescription", "键盘录入模拟器");
        res.set("ProductName", "键盘录入模拟器");
        res.set(
            "FileVersion",
            &std::env::var("CARGO_PKG_VERSION").unwrap_or_default(),
        );
        res.set(
            "ProductVersion",
            &std::env::var("CARGO_PKG_VERSION").unwrap_or_default(),
        );
        res.set("LegalCopyright", "© 2026 Biana_Zheshe. MIT License.");
        res.set("OriginalFilename", "keyboard-typer.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=嵌入 Windows 资源失败（不影响构建）: {e}");
        }
    }
}
