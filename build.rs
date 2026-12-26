fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/window-icon.png");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "BatteryTool");
        res.set(
            "FileDescription",
            "Peripheral Battery Monitor for Cherry & ROG",
        );
        res.set("LegalCopyright", "Copyright (c) 2026 1gcat (MITNC-1.1)");
        if let Err(err) = res.compile() {
            panic!("failed to compile Windows icon/version resources: {err}");
        }
    }
}
