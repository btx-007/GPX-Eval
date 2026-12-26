//! Gives the Windows programs their icon and version details.

fn main() {
    println!("cargo:rerun-if-changed=installer/gpx-eval.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("installer/gpx-eval.ico").set("ProductName", "GPX Eval").set("FileDescription", "GPX Eval");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") && !cfg!(windows) {
        res.set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
    }
    if let Err(e) = res.compile() {
        println!("cargo:warning=no icon in the program: {e}");
    }
}
