//! Gives the Windows program its icon and version details.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/halyard.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../../packaging/windows/halyard.ico")
            .set("ProductName", "Halyard")
            .set("FileDescription", "Halyard")
            .compile()
            .expect("the resource compiler should accept the icon");
    }
}
