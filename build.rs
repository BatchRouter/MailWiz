use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=crates/reader/mailwiz_reader.wasm");
    println!("cargo:rerun-if-changed=crates/reader/mailwiz_reader.sha256");
    println!("cargo:rerun-if-env-changed=MAILWIZ_READER_WASM");
    let bytes = match (
        env::var("PROFILE").as_deref(),
        env::var_os("MAILWIZ_READER_WASM"),
    ) {
        (Ok("debug"), Some(file)) => {
            println!("cargo:rerun-if-changed={}", file.to_string_lossy());
            fs::read(file).expect("rebuilt reader")
        }
        _ => {
            let bytes = fs::read("crates/reader/mailwiz_reader.wasm").expect("bundled guest");
            let hash = fs::read_to_string("crates/reader/mailwiz_reader.sha256").unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(&bytes)),
                hash.trim(),
                "Reader checksum mismatch"
            );
            bytes
        }
    };
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reader.wasm"),
        bytes,
    )
    .unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/mailwiz.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/mailwiz.ico")
            .set("CompanyName", "BatchRouter")
            .set("ProductName", "MailWiz")
            .set("FileDescription", "MailWiz")
            .compile()
            .expect("Windows resource");
    }
}
