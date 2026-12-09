//! Compiles Kerosene (`vendor/kerosene`), the parts of ViceHook it needs (`vendor/vicehook`)
//! and our shim between them and the program (`shim/`). Only a Windows target has any of it.

fn main() {
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=shim");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .include("shim")
        .include("vendor/vicehook/sdk/inc")
        .include("vendor/kerosene/src")
        .include("vendor/kerosene/include")
        .define("_CRT_SECURE_NO_WARNINGS", None)
        // As larp-gpu does: an older msvcp140.dll cannot take the newer mutex constructor.
        .define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None)
        .warnings(false);
    for dir in ["shim", "vendor/vicehook/src", "vendor/kerosene/src"] {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .expect("source folder")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "cpp"))
            .collect();
        files.sort();
        build.files(files);
    }
    build.compile("larp_kerosene");
    println!("cargo:rustc-link-lib=user32");
    println!("cargo:rustc-link-lib=gdi32");
}
