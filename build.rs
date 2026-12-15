fn main() {
    println!("cargo:rerun-if-changed=assets/icons/gearapp.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/gearapp.ico");
        res.set("ProductName", "GearApp");
        res.set(
            "FileDescription",
            "GearApp — Native HID control center for ATK gaming mice",
        );
        if let Err(err) = res.compile() {
            panic!("Failed compiling Windows icon resource: {err}");
        }
    }
}
