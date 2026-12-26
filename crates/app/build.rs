//! Gives the Windows program its icon.

fn main() {
    println!("cargo:rerun-if-env-changed=EMUHUB_VERSION");
    println!("cargo:rerun-if-env-changed=EMUHUB_RELEASES");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../build/windows/icon.ico");
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../build/windows/icon.ico").set("ProductName", "EmuHub").set("FileDescription", "EmuHub");
        r.compile().expect("no se pudo añadir el icono");
    }
}
