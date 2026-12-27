//! Gives the Windows program its icon.

fn main() {
    println!("cargo:rerun-if-env-changed=EMUHUB_VERSION");
    println!("cargo:rerun-if-env-changed=EMUHUB_RELEASES");
    println!("cargo:rerun-if-changed=../../build/windows/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../build/windows/icon.ico").set("ProductName", "EmuHub").set("FileDescription", "EmuHub");
        r.compile().expect("no se pudo añadir el icono");
    }
}
