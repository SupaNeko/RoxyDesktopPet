fn main() {
    tauri_build::build();
    // Tauri 只把资源链接给普通二进制。隐藏 WebView 的测试程序也需要公共控件 v6 清单。
    #[cfg(all(windows, feature = "desktop-smoke"))]
    {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        println!(
            "cargo:rustc-link-arg={}",
            out.join("resource.lib").display()
        );
    }
}
