//! Links icon, manifest and version details into the program. See tools/resource.ps1.
fn main() {
    println!("cargo:rerun-if-changed=assets/freeplay.res");
    println!("cargo:rustc-link-arg-bins={}/assets/freeplay.res", std::env::var("CARGO_MANIFEST_DIR").unwrap());
}
