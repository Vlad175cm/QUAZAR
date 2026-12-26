//! Offline helper: read a password from stdin and print an Argon2id PHC hash
//! suitable for `password_hash` in `~/.config/quazar/config.toml`.
//!
//! Usage:
//!   printf '%s' 'my secret' | cargo run -p quazar-core --example hash_password
//!
//! This only prints the hash; it does not read or modify any configuration.

use std::io::{self, Read};

use quazar_core::{AppConfig, Paths};

fn main() {
    let mut password = String::new();
    if let Err(err) = io::stdin().read_to_string(&mut password) {
        eprintln!("hash_password: cannot read stdin: {err}");
        std::process::exit(1);
    }
    let password = password.trim_end_matches(['\r', '\n']);
    if password.trim().is_empty() {
        eprintln!("hash_password: empty password");
        std::process::exit(2);
    }
    let root = std::env::temp_dir().join("quazar-hash-password");
    let paths = Paths::from_root(&root);
    let mut config = AppConfig::default_for(&paths);
    if let Err(err) = config.set_password(password) {
        eprintln!("hash_password: {err}");
        std::process::exit(3);
    }
    match config.password_hash {
        Some(hash) => println!("{hash}"),
        None => {
            eprintln!("hash_password: no hash produced");
            std::process::exit(4);
        }
    }
}
