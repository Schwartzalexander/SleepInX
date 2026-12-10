fn main() {
    println!("cargo:rerun-if-changed=sleepinx.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut res = winres::WindowsResource::new();
        res.set_icon("sleepinx.ico");
        res.set("FileDescription", "Sleep In X");
        res.set("ProductName", "Sleep In X");
        res.compile().expect("failed to embed Windows icon");
    }
}
