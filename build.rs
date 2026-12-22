// Ikon og manifest er kompilert på forhånd: windres spillrom.rc -O coff -o spillrom.o
fn main() {
    println!("cargo:rerun-if-changed=assets/spillrom.o");
    println!("cargo:rustc-link-arg-bins={}/assets/spillrom.o", std::env::var("CARGO_MANIFEST_DIR").unwrap());
}
