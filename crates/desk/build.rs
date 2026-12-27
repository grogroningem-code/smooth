//! Gives the program the same icon and manifest as the bar.
fn main() {
    println!("cargo:rerun-if-changed=../shell/res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../shell/res/smooth.ico").set_manifest_file("../shell/res/smooth.manifest").set("ProductName", "Smooth").set("FileDescription", "Smooth desktop");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon: {e}");
    }
}
