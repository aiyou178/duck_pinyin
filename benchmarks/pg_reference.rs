#[allow(dead_code)]
mod english {
    include!(concat!(env!("PG_PINYIN_ROOT"), "/src/english.rs"));
}
#[allow(dead_code)]
mod frozen_dict {
    include!(concat!(env!("PG_PINYIN_ROOT"), "/src/frozen_dict.rs"));
}
#[allow(dead_code)]
mod romanization {
    include!(concat!(env!("PG_PINYIN_ROOT"), "/src/romanization.rs"));
}
use romanization::{CharDictionary, CharLookup, WordLookup, WordTrie};
use std::env;
use std::fs;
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
    let char_lookup = CharLookup::Live(&chars);
    let word_lookup = WordLookup::Live(&words);
    let mut out = io::BufWriter::new(io::stdout().lock());

    let mut args = env::args().skip(1);
    if let Some(flag) = args.next()
        && flag == "--sentences"
    {
        let path = args.next().expect("missing --sentences path");
        let text = fs::read_to_string(path)?;
        for line in text.lines() {
            let tokens = romanization::initials_query_tokens_with_lookup(
                line,
                char_lookup,
                None,
                word_lookup,
                None,
            );
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                line,
                romanization::romanize([line], &chars, None, &words, None),
                romanization::romanize_english_with_lookup(
                    [line],
                    char_lookup,
                    None,
                    word_lookup,
                    None,
                    true
                ),
                romanization::romanize_english_with_lookup(
                    [line],
                    char_lookup,
                    None,
                    word_lookup,
                    None,
                    false
                ),
                romanization::romanize_initials_with_lookup(
                    [line],
                    char_lookup,
                    None,
                    word_lookup,
                    None
                ),
                tokens.join(" "),
                romanization::romanize_filtered_with_lookup(
                    [line],
                    char_lookup,
                    None,
                    word_lookup,
                    None
                ),
                english::stem_english_word(line),
                english::normalize_english_text(line, true),
                english::normalize_english_text(line, false),
            )?;
        }
        return out.flush();
    }

    for (key, _) in entries(CHARS).chain(entries(WORDS)) {
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            key,
            romanization::romanize_chars(key, &chars, None),
            romanization::romanize([key], &chars, None, &words, None),
            romanization::romanize_english_with_lookup(
                [key],
                char_lookup,
                None,
                word_lookup,
                None,
                true
            ),
            romanization::romanize_english_with_lookup(
                [key],
                char_lookup,
                None,
                word_lookup,
                None,
                false
            ),
            romanization::romanize_initials_with_lookup(
                [key],
                char_lookup,
                None,
                word_lookup,
                None
            ),
            romanization::romanize_filtered_with_lookup(
                [key],
                char_lookup,
                None,
                word_lookup,
                None
            ),
        )?;
    }
    out.flush()
}
