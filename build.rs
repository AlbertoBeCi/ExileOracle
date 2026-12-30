fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if cfg!(target_os = "windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "ExileOracle");
        res.set("FileDescription", "ExileOracle — Path of Exile 2 Companion");
        res.compile().expect("Failed to compile Windows icon resource");
    }
}
