fn main() {
    // Windows 清单：Common-Controls / 兼容性 / DPI 感知来自 Tauri 默认值，
    // 额外声明 requireAdministrator，因为写 hosts 与 ipconfig /flushdns 需要管理员权限。
    let windows =
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows/app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri build script");
}
