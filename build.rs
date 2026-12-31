fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app-window.slint", config)
        .expect("Failed to compile Slint UI (ui/app-window.slint)");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/vaani-studio.ico");
        res.set("ProductName", "Vaani Studio");
        res.set("FileDescription", "Vaani Studio — Offline AI Speech Recognition Workspace");
        res.set("CompanyName", "Vaani Studio");
        res.set("LegalCopyright", "Apache-2.0 License");
        res.compile().expect("Failed to embed Windows application icon resource");
    }
}
