//! Embedded pg_pinyin dictionaries and DuckDB's per-call MAP overlays.

use crate::romanization::{self, CharDictionary, WordTrie};
use std::collections::HashMap;
use std::sync::OnceLock;

const CHAR_CSV: &str = include_str!("../data/pinyin_mapping.csv");
const WORD_CSV: &str = include_str!("../data/pinyin_words.csv");

fn entries(csv: &str) -> impl Iterator<Item = (&str, &str)> {
    csv.lines().filter(|line| !line.is_empty()).map(|line| {
        line.split_once(',')
            .expect("embedded dictionary has two columns")
    })
}

fn characters() -> &'static CharDictionary {
    static CHARS: OnceLock<CharDictionary> = OnceLock::new();
    CHARS.get_or_init(|| CharDictionary::from_pairs(entries(CHAR_CSV)))
}

fn words() -> &'static WordTrie {
    static WORDS: OnceLock<WordTrie> = OnceLock::new();
    WORDS.get_or_init(|| WordTrie::from_pairs(entries(WORD_CSV)))
}

fn pairs(map: &HashMap<String, String>) -> impl Iterator<Item = (&str, &str)> {
    map.iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
}

/// Romanize each supported character, preserving ASCII alphanumeric runs.
pub fn char_romanize(origin: &str) -> String {
    romanization::romanize_chars(origin, characters(), None)
}

/// Resolve the longest dictionary phrase at each character position.
pub fn word_romanize(origin: &str) -> String {
    romanization::romanize([origin], characters(), None, words(), None)
}

/// Romanize pre-segmented input as one document.
pub fn word_tokens(tokens: &[String]) -> String {
    romanization::romanize_segmented(tokens, characters(), words())
}

/// Each element is a separate document. Reuse token storage across the batch.
pub fn word_batch(documents: &[Option<String>]) -> Vec<Option<String>> {
    let mut scratch = Vec::new();
    documents
        .iter()
        .map(|document| {
            document.as_deref().map(|text| {
                romanization::romanize_with_scratch(
                    [text],
                    characters(),
                    None,
                    words(),
                    None,
                    &mut scratch,
                )
            })
        })
        .collect()
}

pub fn char_romanize_with_overrides(origin: &str, overrides: &HashMap<String, String>) -> String {
    let chars = CharDictionary::from_pairs(pairs(overrides));
    romanization::romanize_chars(origin, characters(), Some(&chars))
}

pub fn word_romanize_with_overrides(
    origin: &str,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let chars = CharDictionary::from_pairs(pairs(char_overrides));
    let overlay = WordTrie::from_pairs(pairs(word_overrides));
    romanization::romanize(
        [origin],
        characters(),
        Some(&chars),
        words(),
        Some(&overlay),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_readings_keep_ascii_runs_and_phrase_disambiguation() {
        assert_eq!(char_romanize("我ABC们123"), "wo abc men 123");
        assert_eq!(word_romanize("重庆银行"), "chong qing yin hang");
        assert_eq!(char_romanize("， ！\t\n"), "");
    }

    #[test]
    fn explicit_overlays_override_readings_choose_longest_phrases_and_remain_per_call() {
        let chars = HashMap::from([
            ("甲".to_string(), "|FIRST|unused|".to_string()),
            ("丁".to_string(), "|LAST|".to_string()),
        ]);
        let words = HashMap::from([
            ("甲乙".to_string(), "short phrase".to_string()),
            ("甲乙丙".to_string(), "longest phrase wins".to_string()),
        ]);
        assert_eq!(char_romanize_with_overrides("甲丁", &chars), "first last");
        assert_eq!(
            word_romanize_with_overrides("甲乙丙丁", &chars, &words),
            "longest phrase wins last"
        );
        assert_eq!(char_romanize("丁"), "ding");
    }

    #[test]
    fn segmented_input_normalizes_ascii_and_preserves_opaque_token_boundaries() {
        let tokens = [" 重庆 ", " ABC ", "", "unknown-token"].map(str::to_string);
        assert_eq!(word_tokens(&tokens), "chong qing abc unknown-token");
    }
}
