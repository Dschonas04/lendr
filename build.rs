fn main() {
    println!("cargo:rerun-if-changed=assets/spreadr.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/spreadr.ico");
        res.set("ProductName", "Spreadr");
        res.set("FileDescription", "Spreadr: Grafikkarte im Netz verleihen");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Symbol nicht eingebettet: {e}");
        }
    }
}
