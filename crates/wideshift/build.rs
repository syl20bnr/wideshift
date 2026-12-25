fn main() {
    // The deep Iced layout and text stacks in unoptimized builds can exceed
    // the default 1 MiB main thread stack.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:16777216");
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/app.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/app.ico")
            .set("ProductName", "WideShift")
            .set("FileDescription", "WideShift")
            .set("CompanyName", "Sylvain Benner")
            .set("LegalCopyright", "© Sylvain Benner")
            .compile()
            .expect("embed the WideShift icon");
    }
}
