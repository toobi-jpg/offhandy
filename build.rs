//! The client starts at every call, and it needs only kernel32. So the other DLLs load when the engine or the view uses them first: at the
//! start they would take 7 of 28 ms. tests/web_tests.py checks that none is missing in this list.

const LATER: [&str; 18] = [
    "advapi32",
    "api-ms-win-shcore-scaling-l1-1-1",
    "bcryptprimitives",
    "dwmapi",
    "dwrite",
    "gdi32",
    "iphlpapi",
    "ole32",
    "oleacc",
    "oleaut32",
    "propsys",
    "shell32",
    "shlwapi",
    "user32",
    "userenv",
    "version",
    "winmm",
    "ws2_32",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for dll in LATER {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800"); // those of the start come only from Windows, for the others see main.rs
}
