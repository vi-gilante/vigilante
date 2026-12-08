//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.

fn main() {
    println!("cargo:rerun-if-changed=d3d12ma");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        // MSVC 14.40 made std::mutex's constructor constexpr: a program built so, run with an
        // older msvcp140.dll, reads a null pointer at the first lock (a crash at start in
        // MSVCP140.dll under D3D12MA). This keeps the constructor that every runtime knows.
        .define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None)
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false)
        .compile("larp_d3d12ma");
}
