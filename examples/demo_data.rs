//! Fills a data folder with simulated sessions, for screenshots and measurements only.
//! Usage: `cargo run --release --example demo_data -- <folder> <sessions>`

#[path = "../tests/common/mod.rs"]
mod common;

use keywright::db::{repository::Repository, unix_now};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(dir), Some(n)) = (args.next(), args.next().and_then(|n| n.parse().ok())) else {
        eprintln!("usage: demo_data <folder> <sessions>");
        std::process::exit(2);
    };
    std::fs::create_dir_all(&dir).expect("folder can be created");
    let path = std::path::Path::new(&dir).join("keywright.db");
    assert!(!path.exists(), "{} exists already", path.display());
    let mut repo = Repository::open(&path).expect("database opens");
    common::fill(&mut repo, 1, n, 6, unix_now());
    println!("{n} sessions written to {}", path.display());
}
