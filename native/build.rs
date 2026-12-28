//! Windows'ta uygulama dosyasına simgeyi ve adını göm.

fn main() {
    println!("cargo:rerun-if-changed=icons/flux.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("icons/flux.ico").set("ProductName", "Flux Music").set("FileDescription", "Flux Music").compile().unwrap();
}
