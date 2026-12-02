#[allow(dead_code)]
mod romanization {
    include!(concat!(env!("PG_PINYIN_ROOT"), "/src/romanization.rs"));
}
use romanization::{CharDictionary, WordTrie};
use std::io::{self, Write};

const CHARS: &str = include_str!(concat!(
    env!("PG_PINYIN_ROOT"),
    "/sql/data/pinyin_mapping.csv"
));
const WORDS: &str = include_str!(concat!(
    env!("PG_PINYIN_ROOT"),
    "/sql/data/pinyin_words.csv"
));

fn entries(csv: &str) -> impl Iterator<Item = (&str, &str)> {
    csv.lines().map(|line| line.split_once(',').unwrap())
}

fn main() -> io::Result<()> {
    let chars = CharDictionary::from_pairs(entries(CHARS));
    let words = WordTrie::from_pairs(entries(WORDS));
    let mut out = io::BufWriter::new(io::stdout().lock());
    for (key, _) in entries(CHARS).chain(entries(WORDS)) {
        writeln!(
            out,
            "{}\t{}\t{}",
            key,
            romanization::romanize_chars(key, &chars, None),
            romanization::romanize([key], &chars, None, &words, None)
        )?;
    }
    out.flush()
}
