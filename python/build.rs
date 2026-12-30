//! Tells the module which version of the engine it contains, as recorded in `Cargo.lock`.

use std::{env, fs, path::Path};

fn main() {
    let lock = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("Cargo.lock");
    println!("cargo::rerun-if-changed={}", lock.display());
    // Git on Windows may have written it with \r\n.
    let text =
        (fs::read_to_string(&lock).expect("Cargo.lock next to Cargo.toml")).replace('\r', "");
    let version = text
        .split("[[package]]")
        .find(|package| package.contains("name = \"gekkzero-core\"\n"))
        .and_then(|package| package.split("version = \"").nth(1)?.split('"').next())
        .expect("gekkzero-core in Cargo.lock");
    println!("cargo::rustc-env=GEKKZERO_ENGINE_VERSION={version}");
}
