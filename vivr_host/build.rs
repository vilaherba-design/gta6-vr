//! (0.5.19) Builds the PureDark AFW bridge (`cpp/pd.cpp`, from larp-vr, GPL-3.0) into the DLL.
//! Only a Windows target has D3D12.

fn main() {
    println!("cargo:rerun-if-changed=cpp/pd.cpp");
    println!("cargo:rerun-if-changed=cpp/pd_list.inl");
    println!("cargo:rerun-if-changed=cpp/pd_prepare.inl");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        // As larp-vr: avoids the MSVC 17.10+ constexpr std::mutex break on older redistributables.
        .define("_DISABLE_CONSTEXPR_MUTEX_CONSTRUCTOR", None)
        .file("cpp/pd.cpp")
        .warnings(false);
    if let Ok(dir) = std::env::var("VIVR_DXMATH_INCLUDE") {
        // Only for checks with a compiler whose headers lack DirectXMath (MinGW).
        build.include(dir);
    }
    if build.get_compiler().is_like_msvc() {
        build.flag("/EHsc");
    }
    build.compile("vivr_pd");
    // After the library (GNU ld takes them in order).
    println!("cargo:rustc-link-lib=d3d12");
    println!("cargo:rustc-link-lib=d3dcompiler");
    println!("cargo:rustc-link-lib=bcrypt");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        println!("cargo:rustc-link-lib=uuid");
    }
}
