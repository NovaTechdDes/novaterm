//! En Windows, incrusta el icono en novaterm.exe (el que se ve en el Explorador y en la barra de tareas).

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/icon.ico");
        res.compile().expect("no se pudo incrustar el icono");
    }
}
