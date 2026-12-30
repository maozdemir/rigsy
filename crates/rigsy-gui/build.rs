//! Gives the Windows program its icon and version details.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/rigsy.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../packaging/windows/rigsy.ico")
            .set("ProductName", "Rigsy")
            .set("FileDescription", "Rigsy")
            .compile()
            .expect("the resource compiler should accept the icon");
    }
}
