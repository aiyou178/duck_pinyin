//! Database-independent romanization ported from pg_pinyin at the revision in data/import.json.
//!
//! Built-in dictionaries are immutable. Explicit per-call overlays replace PostgreSQL
//! suffix tables, so results have no dependency on database-global mutable state.

use std::collections::HashMap;
use std::mem;
use std::sync::OnceLock;

const CHAR_CSV: &str = include_str!("../data/pinyin_mapping.csv");
const WORD_CSV: &str = include_str!("../data/pinyin_words.csv");

static CHAR_DICTIONARY: OnceLock<HashMap<String, String>> = OnceLock::new();
static WORD_DICTIONARY: OnceLock<WordDictionary> = OnceLock::new();

struct WordDictionary {
    words: HashMap<String, String>,
    max_word_len: usize,
}

fn parse_dictionary(csv: &str) -> HashMap<String, String> {
    csv.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (key, value) = line
                .trim_end_matches('\r')
                .split_once(',')
                .expect("embedded dictionary has exactly two columns");
            (key.to_string(), value.to_string())
        })
        .collect()
}

fn char_dictionary() -> &'static HashMap<String, String> {
    CHAR_DICTIONARY.get_or_init(|| parse_dictionary(CHAR_CSV))
}

fn word_dictionary() -> &'static WordDictionary {
    WORD_DICTIONARY.get_or_init(|| {
        let words = parse_dictionary(WORD_CSV);
        let max_word_len = words
            .keys()
            .map(|word| word.chars().count())
            .max()
            .unwrap_or(0);
        WordDictionary {
            words,
            max_word_len,
        }
    })
}

struct MapView<'a> {
    base: &'a HashMap<String, String>,
    overrides: Option<&'a HashMap<String, String>>,
}

impl MapView<'_> {
    fn get(&self, key: &str) -> Option<&String> {
        self.overrides
            .and_then(|map| map.get(key))
            .or_else(|| self.base.get(key))
    }

    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PieceKind {
    AsciiRun,
    Space,
    Other,
}

#[derive(Clone, Debug)]
struct Piece {
    value: String,
    kind: PieceKind,
}
fn split_input(input: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut ascii_run = String::new();

    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            ascii_run.push(ch);
            continue;
        }

        if !ascii_run.is_empty() {
            pieces.push(Piece {
                value: mem::take(&mut ascii_run),
                kind: PieceKind::AsciiRun,
            });
        }

        pieces.push(Piece {
            value: ch.to_string(),
            kind: if ch.is_whitespace() {
                PieceKind::Space
            } else {
                PieceKind::Other
            },
        });
    }

    if !ascii_run.is_empty() {
        pieces.push(Piece {
            value: ascii_run,
            kind: PieceKind::AsciiRun,
        });
    }

    pieces
}

fn romanize_first_pinyin(raw: &str) -> String {
    let mut first = String::new();

    for part in raw.split('|') {
        if !part.is_empty() {
            first = part.to_ascii_lowercase();
            break;
        }
    }

    if first.is_empty() {
        raw.to_ascii_lowercase()
    } else {
        first
    }
}

fn romanize_pinyin_phrase(raw: &str) -> String {
    let mut out = Vec::new();
    for part in raw.split_whitespace() {
        let token = romanize_first_pinyin(part);
        if !token.is_empty() {
            out.push(token);
        }
    }

    if out.is_empty() {
        romanize_first_pinyin(raw)
    } else {
        out.join(" ")
    }
}

fn is_han_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }

    let mut chars = token.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => !ch.is_whitespace() && !ch.is_ascii_alphanumeric(),
        _ => false,
    }
}

fn is_han_char(ch: char) -> bool {
    !ch.is_whitespace() && !ch.is_ascii_alphanumeric()
}

fn is_han_phrase(token: &str) -> bool {
    !token.is_empty() && token.chars().all(is_han_char)
}

fn romanize_plain_text_with_char_map(origin: &str, char_map: &MapView<'_>) -> String {
    let pieces = split_input(origin);
    let mut out = String::new();
    let mut last_is_space = true;

    for piece in pieces {
        match piece.kind {
            PieceKind::AsciiRun => {
                out.push_str(&piece.value.to_ascii_lowercase());
                last_is_space = false;
            }
            PieceKind::Space => {
                if !last_is_space {
                    out.push(' ');
                    last_is_space = true;
                }
            }
            PieceKind::Other => {
                if char_map.contains_key(&piece.value) {
                    out.push_str(&piece.value);
                    last_is_space = false;
                } else if !last_is_space {
                    out.push(' ');
                    last_is_space = true;
                }
            }
        }
    }

    out.trim().to_string()
}

fn tokenize_plain(romanized_text: &str) -> Vec<String> {
    if romanized_text.is_empty() {
        return Vec::new();
    }

    let mut tokens = Vec::new();
    let mut ascii_run = String::new();

    for ch in romanized_text.chars() {
        if ch.is_ascii_alphanumeric() {
            ascii_run.push(ch.to_ascii_lowercase());
            continue;
        }

        if !ascii_run.is_empty() {
            tokens.push(mem::take(&mut ascii_run));
        }

        if ch.is_whitespace() {
            continue;
        }

        tokens.push(ch.to_string());
    }

    if !ascii_run.is_empty() {
        tokens.push(ascii_run);
    }

    tokens
}

fn map_token(token: &str, char_map: &MapView<'_>) -> String {
    if token.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return token.to_ascii_lowercase();
    }

    if let Some(mapped) = char_map.get(token) {
        romanize_pinyin_phrase(mapped)
    } else {
        token.to_string()
    }
}

fn pinyin_char_romanize_with_char_map(origin: &str, char_map: &MapView<'_>) -> String {
    let romanized_text = romanize_plain_text_with_char_map(origin, char_map);
    let tokens = tokenize_plain(&romanized_text);

    if tokens.is_empty() {
        return String::new();
    }

    let mut out = Vec::with_capacity(tokens.len());
    for token in tokens {
        out.push(map_token(&token, char_map));
    }
    out.join(" ")
}

fn map_word_fallback(token: &str, char_map: &MapView<'_>) -> String {
    if token.chars().all(|ch| ch.is_ascii_alphanumeric()) {
        return token.to_ascii_lowercase();
    }

    if token.chars().count() == 1 {
        return map_token(token, char_map);
    }

    if !is_han_phrase(token) {
        return token.to_string();
    }

    let mut parts = Vec::new();
    for ch in token.chars() {
        parts.push(map_token(&ch.to_string(), char_map));
    }
    parts.join(" ")
}

fn romanize_word_tokens_with_maps(
    mut tokens: Vec<String>,
    char_map: &MapView<'_>,
    word_map: &MapView<'_>,
    max_word_len: usize,
) -> String {
    tokens.retain(|token| !token.is_empty());
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = Vec::with_capacity(tokens.len());
    let mut idx = 0usize;

    while idx < tokens.len() {
        if let Some(mapped) = word_map.get(&tokens[idx]) {
            out.push(romanize_pinyin_phrase(mapped));
            idx += 1;
            continue;
        }

        if max_word_len >= 2 && is_han_token(&tokens[idx]) {
            let mut candidate = String::new();
            let max_end = usize::min(tokens.len(), idx + max_word_len);
            let mut best: Option<(usize, String)> = None;

            for (end, token) in tokens.iter().enumerate().take(max_end).skip(idx) {
                if !is_han_token(token) {
                    break;
                }

                candidate.push_str(token);
                let span = end - idx + 1;

                if span >= 2
                    && let Some(mapped) = word_map.get(&candidate)
                {
                    best = Some((span, romanize_pinyin_phrase(mapped)));
                }
            }

            if let Some((span, mapped)) = best {
                out.push(mapped);
                idx += span;
                continue;
            }
        }

        out.push(map_word_fallback(&tokens[idx], char_map));
        idx += 1;
    }

    out.join(" ")
}

fn pinyin_word_romanize_with_maps(
    origin: &str,
    char_map: &MapView<'_>,
    word_map: &MapView<'_>,
    max_word_len: usize,
) -> String {
    let romanized_text = romanize_plain_text_with_char_map(origin, char_map);
    let tokens = tokenize_plain(&romanized_text);
    romanize_word_tokens_with_maps(tokens, char_map, word_map, max_word_len)
}

/// Romanize each supported character, preserving ASCII alphanumeric runs.
pub fn char_romanize(origin: &str) -> String {
    let chars = MapView {
        base: char_dictionary(),
        overrides: None,
    };
    pinyin_char_romanize_with_char_map(origin, &chars)
}

/// Romanize using the longest dictionary phrase at each character position.
pub fn word_romanize(origin: &str) -> String {
    let dictionary = word_dictionary();
    let chars = MapView {
        base: char_dictionary(),
        overrides: None,
    };
    let words = MapView {
        base: &dictionary.words,
        overrides: None,
    };
    pinyin_word_romanize_with_maps(origin, &chars, &words, dictionary.max_word_len)
}

/// Romanize already segmented tokens. Known phrase tokens keep their boundaries.
/// Adjacent single-character tokens may be joined by longest dictionary matches.
pub fn word_tokens(tokens: &[String]) -> String {
    let dictionary = word_dictionary();
    let chars = MapView {
        base: char_dictionary(),
        overrides: None,
    };
    let words = MapView {
        base: &dictionary.words,
        overrides: None,
    };
    let tokens = tokens
        .iter()
        .filter_map(|token| {
            let token = token.trim();
            if token.is_empty() {
                None
            } else if token.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                Some(token.to_ascii_lowercase())
            } else {
                Some(token.to_string())
            }
        })
        .collect();
    romanize_word_tokens_with_maps(tokens, &chars, &words, dictionary.max_word_len)
}

/// Apply per-call character readings over the embedded character dictionary.
/// Keys are Unicode characters and values use the upstream pipe/space reading format.
pub fn char_romanize_with_overrides(origin: &str, overrides: &HashMap<String, String>) -> String {
    let chars = MapView {
        base: char_dictionary(),
        overrides: Some(overrides),
    };
    pinyin_char_romanize_with_char_map(origin, &chars)
}

/// Apply per-call character and phrase readings over the embedded dictionaries.
pub fn word_romanize_with_overrides(
    origin: &str,
    char_overrides: &HashMap<String, String>,
    word_overrides: &HashMap<String, String>,
) -> String {
    let dictionary = word_dictionary();
    let chars = MapView {
        base: char_dictionary(),
        overrides: Some(char_overrides),
    };
    let words = MapView {
        base: &dictionary.words,
        overrides: Some(word_overrides),
    };
    let max_word_len = word_overrides
        .keys()
        .map(|word| word.chars().count())
        .max()
        .unwrap_or(0)
        .max(dictionary.max_word_len);
    pinyin_word_romanize_with_maps(origin, &chars, &words, max_word_len)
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
