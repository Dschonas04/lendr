fn main() {
    println!("cargo:rerun-if-changed=assets/lendr.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/lendr.ico");
        res.set("ProductName", "Lendr");
        res.set("FileDescription", "Lendr: Grafikkarte im Netz verleihen");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Symbol nicht eingebettet: {e}");
        }
    }
}
