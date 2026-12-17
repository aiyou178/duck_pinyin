#[allow(dead_code)]
#[path = "src/frozen_dict.rs"]
mod frozen_dict;

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=data/pinyin_mapping.csv");
    println!("cargo:rerun-if-changed=data/pinyin_words.csv");
    println!("cargo:rerun-if-changed=src/frozen_dict.rs");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let mapping_csv = fs::read_to_string(manifest_dir.join("data/pinyin_mapping.csv"))
        .expect("read data/pinyin_mapping.csv");
    let words_csv = fs::read_to_string(manifest_dir.join("data/pinyin_words.csv"))
        .expect("read data/pinyin_words.csv");

    let bundle = frozen_dict::build_frozen_bundle_bytes(&mapping_csv, &words_csv);
    fs::write(out_dir.join("frozen_dict.bin"), bundle).expect("write frozen_dict.bin");
}
