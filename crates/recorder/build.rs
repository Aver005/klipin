//! Подставляет ключ захвата из драйвера, если он лежит в `secrets/nvfbc.key`.
//! Без него программа собирается так же и пишет захватом Windows.

use std::path::Path;
use std::{env, fs};

fn main() {
    let secrets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../secrets");
    println!("cargo:rerun-if-changed={}", secrets.display());
    println!("cargo:rerun-if-changed=build.rs");

    let key = match fs::read_to_string(secrets.join("nvfbc.key")) {
        Ok(text) => format!("Some({:?})", parse(&text)),
        Err(_) => "None".into(),
    };
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("nvfbc_key.rs"), key).unwrap();
}

/// Четыре 32-битных числа в шестнадцатеричной записи. Опечатка должна ронять сборку, а не запись.
fn parse(text: &str) -> [u32; 4] {
    text.split_whitespace()
        .map(|word| u32::from_str_radix(word.trim_start_matches("0x"), 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()
        .and_then(|words| words.try_into().ok())
        .expect("secrets/nvfbc.key: нужны четыре числа вида 0x1234ABCD через пробел")
}
