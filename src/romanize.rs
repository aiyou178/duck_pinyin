//! Compile-time frozen pg_pinyin dictionaries and DuckDB's per-call MAP overlays.

use crate::english::{self, EnglishScratch};
use crate::frozen_dict::{FrozenCharDict, FrozenDictBundle, FrozenWordTrie};
use crate::romanization::{self, CharDictionary, Dicts, WordTrie};
use std::collections::HashMap;
use std::sync::OnceLock;

const FROZEN_BUNDLE_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/frozen_dict.bin"));

pub(crate) type Scratch = romanization::RomanizeScratch;

#[inline]
fn bundle() -> FrozenDictBundle<'static> {
    static BUNDLE: OnceLock<FrozenDictBundle<'static>> = OnceLock::new();
    *BUNDLE.get_or_init(|| FrozenDictBundle::from_bytes(FROZEN_BUNDLE_BYTES))
}

#[inline]
fn characters() -> FrozenCharDict<'static> {
    bundle().chars
}

#[inline]
fn words() -> FrozenWordTrie<'static> {
    bundle().words
}

#[inline]
fn dicts<'a>(
    overlay_chars: Option<&'a CharDictionary>,
    overlay_words: Option<&'a WordTrie>,
) -> Dicts<'a, FrozenCharDict<'static>, FrozenWordTrie<'static>> {
    let bundle = bundle();
    Dicts {
        base_chars: bundle.chars,
        overlay_chars,
        base_words: bundle.words,
        overlay_words,
    }
}

fn pairs(map: &HashMap<String, String>) -> impl Iterator<Item = (&str, &str)> {
    map.iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
}

fn build_char_overlay(map: &HashMap<String, String>) -> Option<CharDictionary> {
    (!map.is_empty()).then(|| CharDictionary::from_pairs(pairs(map)))
}

fn build_word_overlay(map: &HashMap<String, String>) -> Option<WordTrie> {
    (!map.is_empty()).then(|| WordTrie::from_pairs(pairs(map)))
}

// --- Zero-allocation crate-internal kernels reused across DuckDB chunks ---

#[inline]
pub(crate) fn char_romanize_into(
    origin: &str,
    char_overrides: Option<&CharDictionary>,
    out: &mut String,
) {
    romanization::romanize_chars_into(origin, characters(), char_overrides, out);
}

#[inline]
pub(crate) fn word_romanize_into(
    origin: &str,
    char_overrides: Option<&CharDictionary>,
    word_overrides: Option<&WordTrie>,
    scratch: &mut Scratch,
    out: &mut String,
) {
    romanization::romanize_str_into(origin, dicts(char_overrides, word_overrides), scratch, out);
}

#[inline]
pub(crate) fn word_tokens_into<S: AsRef<str>>(tokens: &[S], out: &mut String) {
    romanization::romanize_segmented_into(tokens, characters(), words(), out);
}

#[inline]
pub(crate) fn english_stem_into(word: &str, scratch: &mut EnglishScratch, out: &mut String) {
    english::stem_english_word_into(word, scratch, out);
}

#[inline]
pub(crate) fn english_normalize_into(
    text: &str,
    stem: bool,
    scratch: &mut EnglishScratch,
    out: &mut String,
) {
    english::normalize_english_text_into(text, stem, scratch, out);
}

#[inline]
pub(crate) fn word_romanize_english_into(
    origin: &str,
    stem: bool,
    char_overrides: Option<&CharDictionary>,
    word_overrides: Option<&WordTrie>,
    scratch: &mut Scratch,
    out: &mut String,
) {
    romanization::romanize_english_into(
        origin,
        dicts(char_overrides, word_overrides),
        stem,
        scratch,
        out,
    );
}

#[inline]
pub(crate) fn initials_into(
    origin: &str,
    char_overrides: Option<&CharDictionary>,
    word_overrides: Option<&WordTrie>,
    scratch: &mut Scratch,
    out: &mut String,
) {
    romanization::romanize_initials_into(
        origin,
        dicts(char_overrides, word_overrides),
        scratch,
        out,
    );
}

#[inline]
pub(crate) fn initials_query_tokens_into(
    query: &str,
    scratch: &mut Scratch,
    out: &mut Vec<String>,
) {
    out.clear();
    initials_query_tokens_append(query, scratch, out);
}

#[inline]
pub(crate) fn initials_query_tokens_append(
    query: &str,
    scratch: &mut Scratch,
    out: &mut Vec<String>,
) {
    romanization::initials_query_tokens_append(query, dicts(None, None), scratch, out);
}

#[inline]
pub(crate) fn word_romanize_filtered_into(
    origin: &str,
    char_overrides: Option<&CharDictionary>,
    word_overrides: Option<&WordTrie>,
    scratch: &mut Scratch,
    out: &mut String,
) {
    romanization::romanize_filtered_into(
        origin,
        dicts(char_overrides, word_overrides),
        scratch,
        out,
    );
}

// --- Public Rust API ---

/// Romanize each supported character, preserving ASCII alphanumeric runs.
pub fn char_romanize(origin: &str) -> String {
    let mut out = String::with_capacity(origin.len());
    char_romanize_into(origin, None, &mut out);
    out
}

/// Resolve the longest dictionary phrase at each character position.
pub fn word_romanize(origin: &str) -> String {
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_into(origin, None, None, &mut scratch, &mut out);
    out
}

/// Romanize pre-segmented input as one document.
pub fn word_tokens(tokens: &[String]) -> String {
    let mut out = String::new();
    word_tokens_into(tokens, &mut out);
    out
}

/// Each element is a separate document. Reuse token storage across the batch.
pub fn word_batch(documents: &[Option<String>]) -> Vec<Option<String>> {
    let mut scratch = Scratch::default();
    documents
        .iter()
        .map(|document| {
            document.as_deref().map(|text| {
                let mut out = String::with_capacity(text.len());
                word_romanize_into(text, None, None, &mut scratch, &mut out);
                out
            })
        })
        .collect()
}

pub fn char_romanize_with_overrides(origin: &str, overrides: &HashMap<String, String>) -> String {
    let chars = build_char_overlay(overrides);
    let mut out = String::with_capacity(origin.len());
    char_romanize_into(origin, chars.as_ref(), &mut out);
    out
}

pub fn word_romanize_with_overrides(
    origin: &str,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let chars = build_char_overlay(char_overrides);
    let overlay = build_word_overlay(word_overrides);
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_into(
        origin,
        chars.as_ref(),
        overlay.as_ref(),
        &mut scratch,
        &mut out,
    );
    out
}

/// Fold accents/fullwidth forms, strip possessives, and stem a single English word with Porter2.
pub fn english_stem(word: &str) -> String {
    let mut scratch = EnglishScratch::default();
    let mut out = String::with_capacity(word.len());
    english_stem_into(word, &mut scratch, &mut out);
    out
}

/// Normalize English and mixed-punctuation text with optional Porter2 stemming.
pub fn english_normalize(text: &str, stem: bool) -> String {
    let mut scratch = EnglishScratch::default();
    let mut out = String::with_capacity(text.len());
    english_normalize_into(text, stem, &mut scratch, &mut out);
    out
}

/// Romanize Chinese phrases and normalize/stem embedded English words.
pub fn word_romanize_english(origin: &str, stem: bool) -> String {
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_english_into(origin, stem, None, None, &mut scratch, &mut out);
    out
}

/// Romanize Chinese phrases with overrides and normalize/stem embedded English words.
pub fn word_romanize_english_with_overrides(
    origin: &str,
    stem: bool,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let chars = build_char_overlay(char_overrides);
    let overlay = build_word_overlay(word_overrides);
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_english_into(
        origin,
        stem,
        chars.as_ref(),
        overlay.as_ref(),
        &mut scratch,
        &mut out,
    );
    out
}

/// Romanize each document independently with English normalization and optional stemming.
pub fn word_romanize_english_batch(
    documents: &[Option<String>],
    stem: bool,
) -> Vec<Option<String>> {
    let mut scratch = Scratch::default();
    documents
        .iter()
        .map(|document| {
            document.as_deref().map(|text| {
                let mut out = String::with_capacity(text.len());
                word_romanize_english_into(text, stem, None, None, &mut scratch, &mut out);
                out
            })
        })
        .collect()
}

/// Emit polyphone-aware space-separated positional initials.
pub fn initials(origin: &str) -> String {
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len() / 2);
    initials_into(origin, None, None, &mut scratch, &mut out);
    out
}

/// Emit polyphone-aware space-separated positional initials with per-call overrides.
pub fn initials_with_overrides(
    origin: &str,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let chars = build_char_overlay(char_overrides);
    let overlay = build_word_overlay(word_overrides);
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len() / 2);
    initials_into(
        origin,
        chars.as_ref(),
        overlay.as_ref(),
        &mut scratch,
        &mut out,
    );
    out
}

/// Emit positional initials for each document independently.
pub fn initials_batch(documents: &[Option<String>]) -> Vec<Option<String>> {
    let mut scratch = Scratch::default();
    documents
        .iter()
        .map(|document| {
            document.as_deref().map(|text| {
                let mut out = String::with_capacity(text.len() / 2);
                initials_into(text, None, None, &mut scratch, &mut out);
                out
            })
        })
        .collect()
}

/// Parse an ASCII, fullwidth, or Han initials query into positional single-character tokens.
pub fn initials_query_tokens(query: &str) -> Vec<String> {
    let mut scratch = Scratch::default();
    let mut out = Vec::new();
    initials_query_tokens_into(query, &mut scratch, &mut out);
    out
}

/// Opt-in conservative filtered romanization dropping standalone structural particles in longer text.
pub fn word_romanize_filtered(origin: &str) -> String {
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_filtered_into(origin, None, None, &mut scratch, &mut out);
    out
}

/// Opt-in conservative filtered romanization with per-call overrides.
pub fn word_romanize_filtered_with_overrides(
    origin: &str,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let chars = build_char_overlay(char_overrides);
    let overlay = build_word_overlay(word_overrides);
    let mut scratch = Scratch::default();
    let mut out = String::with_capacity(origin.len());
    word_romanize_filtered_into(
        origin,
        chars.as_ref(),
        overlay.as_ref(),
        &mut scratch,
        &mut out,
    );
    out
}

/// Opt-in conservative filtered romanization for each document independently.
pub fn word_romanize_filtered_batch(documents: &[Option<String>]) -> Vec<Option<String>> {
    let mut scratch = Scratch::default();
    documents
        .iter()
        .map(|document| {
            document.as_deref().map(|text| {
                let mut out = String::with_capacity(text.len());
                word_romanize_filtered_into(text, None, None, &mut scratch, &mut out);
                out
            })
        })
        .collect()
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

    #[test]
    fn curated_polyphones_and_v0011_romanizers_match_pg_pinyin() {
        assert_eq!(
            word_romanize("广东省东莞市莞城街道"),
            "guang dong sheng dong guan shi guan cheng jie dao"
        );
        assert_eq!(
            word_romanize("山东省德州市乐陵市"),
            "shan dong sheng de zhou shi la ling shi"
        );
        assert_eq!(
            word_romanize("单田芳查良镛任正非"),
            "shan tian fang zha liang yong ren zheng fei"
        );
        assert_eq!(english_stem("Running"), "run");
        assert_eq!(english_stem("User's"), "user");
        assert_eq!(
            english_normalize("PostgreSQL’s Café naïve résumé ＡＢＣ123 running!", true),
            "postgresql cafe naiv resum abc123 run"
        );
        assert_eq!(
            english_normalize("PostgreSQL’s Café naïve résumé ＡＢＣ123 running!", false),
            "postgresql cafe naive resume abc123 running"
        );
        assert_eq!(
            word_romanize_english("上海 Café 的 running databases 指南", true),
            "shang hai cafe de run databas zhi nan"
        );
        assert_eq!(
            word_romanize_english_batch(
                &[
                    Some("PostgreSQL's running".to_string()),
                    None,
                    Some("重庆 Café".to_string()),
                ],
                true
            ),
            vec![
                Some("postgresql run".to_string()),
                None,
                Some("chong qing cafe".to_string()),
            ]
        );
        assert_eq!(initials("中国银行北京分行"), "z g y h b j f h");
        assert_eq!(initials("二〇〇八"), "e l l b");
        assert_eq!(initials_query_tokens("ZGYH"), ["z", "g", "y", "h"]);
        assert_eq!(initials_query_tokens("中国银行"), ["z", "g", "y", "h"]);
        assert_eq!(initials_query_tokens("二〇〇八"), ["e", "l", "l", "b"]);
        assert_eq!(
            word_romanize_filtered("中国银行的信用卡业务"),
            "zhong guo yin hang xin yong ka ye wu"
        );
        assert_eq!(word_romanize_filtered("好的"), "hao de");
        assert_eq!(
            word_romanize_filtered_batch(&[
                Some("好的".to_string()),
                None,
                Some("中国银行的信用卡业务".to_string()),
            ]),
            vec![
                Some("hao de".to_string()),
                None,
                Some("zhong guo yin hang xin yong ka ye wu".to_string()),
            ]
        );
    }
}
