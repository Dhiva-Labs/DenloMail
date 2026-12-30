fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        println!("cargo:rerun-if-changed=../packaging/windows/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("../packaging/windows/icon.ico")
            .set("ProductName", "Denlo Mail")
            .set("FileDescription", "Denlo Mail")
            .compile()
            .expect("the icon can be added");
    }
}
