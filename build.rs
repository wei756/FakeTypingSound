fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set("ProductName", "FakeTypingSound")
        .set("FileDescription", "FakeTypingSound")
        .set("OriginalFilename", "FakeTypingSound.exe")
        .compile()
        .expect("Windows icon resource");
}
