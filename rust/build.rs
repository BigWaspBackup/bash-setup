fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/bash.ico");
    res.set("ProductName", "BASH Launcher");
    res.set("FileDescription", "BASH Launcher");
    res.set("CompanyName", "BigAussie Script House");
    res.set("LegalCopyright", "Copyright (C) BigAussie Script House");
    res.compile().expect("Failed to compile Windows resources");
}
