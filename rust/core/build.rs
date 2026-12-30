//! The published core omits the JavaScript adapters used by the repository's bindings.
use std::path::Path;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(sdk_has_js_glue)");
    println!("cargo:rerun-if-changed=build.rs");
    if Path::new("src/js_glue.rs").is_file() {
        println!("cargo:rerun-if-changed=src/js_glue.rs");
        println!("cargo:rustc-cfg=sdk_has_js_glue");
    }
}
