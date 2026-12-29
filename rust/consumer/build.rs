//! Capture the actual toolchain used to build the standalone benchmark.
use std::{env, error::Error, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=RUSTC");
    let version = Command::new(env::var("RUSTC")?).arg("-V").output()?;
    if !version.status.success() {
        return Err("failed to read compiler version".into());
    }
    println!(
        "cargo:rustc-env=PRODUCT_RUSTC={}",
        String::from_utf8(version.stdout)?.trim()
    );
    Ok(())
}
