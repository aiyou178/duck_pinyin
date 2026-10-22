//! Query parsing and search over whitespace-separated pinyin token streams.
//!
//! The public patterns retain pg_pinyin's per-token pattern syntax. A phrase
//! regex bounds each wildcard to one canonical space-separated token. The
//! matcher uses dynamic programming, so its slope budget is the total number
//! of skipped tokens over the whole phrase, rather than a separate budget for
//! each gap.

use std::sync::OnceLock;

use crate::query_modes::{self, PinyinQueryDictionary};
use crate::regex_phrase::{self, RegexTokenDictionary};

const TOKEN_CSV: &str = include_str!("../data/pinyin_token.csv");
const MAX_INPUT_SCALARS: usize = 256;
const MAX_OUTPUT_TOKENS: usize = 64;

static COMPAT_DICTIONARY: OnceLock<RegexTokenDictionary> = OnceLock::new();
static QUERY_DICTIONARY: OnceLock<PinyinQueryDictionary> = OnceLock::new();

/// Generate one pg_pinyin-compatible pattern per query token.
///
/// `compat` preserves the original greedy ASCII query parser. `full`,
/// `initials`, `autocomplete`, and `auto` use the upstream Unicode-aware
/// parser. Empty, invalid, or oversized input produces an empty pattern list;
/// an unknown mode is an error. The compatibility parser has the same 256
/// Unicode scalar / 64 output token limits as the other modes.
pub fn patterns(value: &str, mode: &str, generated: bool) -> Result<Vec<String>, String> {
    let parsed_mode = if mode == "compat" {
        None
    } else {
        Some(query_modes::parse_mode(mode)?)
    };
    if value.chars().take(MAX_INPUT_SCALARS + 1).count() > MAX_INPUT_SCALARS {
        return Ok(Vec::new());
    }
    let patterns = match parsed_mode {
        None => {
            let dictionary = COMPAT_DICTIONARY.get_or_init(|| {
                RegexTokenDictionary::from_tokens(regex_phrase::tokens_from_pinyin_token_csv(
                    TOKEN_CSV,
                ))
            });
            regex_phrase::pinyin_regex_phrase_patterns(value, generated, dictionary)
                .unwrap_or_default()
        }
        Some(mode) => {
            let dictionary =
                QUERY_DICTIONARY.get_or_init(|| PinyinQueryDictionary::from_token_csv(TOKEN_CSV));
            query_modes::pinyin_regex_phrase_patterns(value, mode, generated, dictionary)
        }
    };
    if patterns.len() > MAX_OUTPUT_TOKENS {
        Ok(Vec::new())
    } else {
        Ok(patterns)
    }
}

/// Generate a DuckDB RE2-compatible regex for a contiguous phrase.
///
/// The input stream must use single spaces between tokens, as the romanizers
/// emit. Empty or invalid queries produce `a^`, which cannot match. Positive
/// slope is supported by [`matches`] instead of expanding an exponential
/// number of gap distributions into a regular expression.
pub fn phrase_regex(
    value: &str,
    mode: &str,
    generated: bool,
    slope: i32,
) -> Result<String, String> {
    validate_slope(slope)?;
    if slope != 0 {
        return Err("phrase regex helpers support slope 0 only; use pinyin_matches for a positive total skipped-token budget".to_string());
    }
    let patterns = patterns(value, mode, generated)?;
    if patterns.is_empty() {
        return Ok("a^".to_string());
    }
    let bounded: Vec<String> = patterns
        .iter()
        .map(|pattern| pattern.replace("[^|]*", "[^| ]*").replace(".*", "[^ ]*"))
        .collect();
    Ok(format!("(^| ){}($| )", bounded.join(" ")))
}

fn validate_slope(slope: i32) -> Result<usize, String> {
    usize::try_from(slope).map_err(|_| "pinyin phrase slope must be nonnegative".to_string())
}

enum TokenPattern {
    Exact(String),
    Prefix(String),
    GeneratedExact(String),
    GeneratedPrefix(String),
    LegacyGeneratedPrefix(String),
}

impl TokenPattern {
    // Only parser-generated patterns reach this conversion. The parser emits
    // alphabetic literals and these five fixed pattern forms, never user regex.
    fn from_pattern(pattern: String) -> Self {
        if let Some(prefix) = pattern
            .strip_prefix(r".*\|")
            .and_then(|tail| tail.strip_suffix(".*"))
        {
            Self::LegacyGeneratedPrefix(prefix.to_string())
        } else if let Some(group) = pattern
            .strip_prefix('(')
            .and_then(|tail| tail.strip_suffix(')'))
        {
            let (plain, _) = group
                .split_once(r"|.*\|")
                .expect("upstream generated pattern grammar");
            if let Some(prefix) = plain.strip_suffix(".*") {
                Self::GeneratedPrefix(prefix.to_string())
            } else {
                Self::GeneratedExact(plain.to_string())
            }
        } else if let Some(prefix) = pattern.strip_suffix(".*") {
            Self::Prefix(prefix.to_string())
        } else {
            Self::Exact(pattern)
        }
    }

    fn matches(&self, token: &str) -> bool {
        match self {
            Self::Exact(value) => token == value,
            Self::Prefix(prefix) => token.starts_with(prefix),
            Self::LegacyGeneratedPrefix(prefix) => token.contains(&format!("|{prefix}")),
            Self::GeneratedExact(value) => token == value || token.contains(&format!("|{value}|")),
            Self::GeneratedPrefix(prefix) => {
                token.starts_with(prefix)
                    || token.match_indices('|').any(|(position, _)| {
                        let alternative = &token[position + 1..];
                        alternative.starts_with(prefix) && alternative.contains('|')
                    })
            }
        }
    }
}

/// Match an ordered phrase anywhere in a whitespace-separated pinyin stream.
///
/// A slope of zero requires consecutive tokens. A positive slope permits at
/// most that many skipped tokens in total between the first and last matched
/// query tokens. Tokens before or after the phrase do not consume the budget.
/// This operates on already romanized streams; callers choose character/word
/// romanization explicitly. The stream is case-sensitive, matching the regex
/// and the lowercase output of the romanizers.
pub fn matches(
    value: &str,
    query: &str,
    mode: &str,
    generated: bool,
    slope: i32,
) -> Result<bool, String> {
    let budget = validate_slope(slope)?;
    let patterns: Vec<TokenPattern> = patterns(query, mode, generated)?
        .into_iter()
        .map(TokenPattern::from_pattern)
        .collect();
    if patterns.is_empty() {
        return Ok(false);
    }
    // costs[q] is the least number of skips after matching q query tokens.
    // The zero-token state is always available, allowing a phrase to start
    // anywhere without charging leading document tokens to its slope.
    let mut costs = vec![None; patterns.len()];
    costs[0] = Some(0usize);
    for token in value.split_whitespace() {
        let mut next = vec![None; patterns.len()];
        next[0] = Some(0);
        for (matched, cost) in costs.iter().enumerate() {
            let Some(cost) = *cost else {
                continue;
            };
            if patterns[matched].matches(token) {
                if matched + 1 == patterns.len() {
                    return Ok(true);
                }
                let slot = &mut next[matched + 1];
                *slot = Some(slot.map_or(cost, |current: usize| current.min(cost)));
            }
            if matched > 0 && cost < budget {
                let slot = &mut next[matched];
                let skipped = cost + 1;
                *slot = Some(slot.map_or(skipped, |current: usize| current.min(skipped)));
            }
        }
        costs = next;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_budget_is_total_across_all_gaps_and_ignores_surrounding_tokens() {
        let document = "outside ni skip hao skip ma outside";
        assert!(!matches(document, "ni hao ma", "full", false, 1).unwrap());
        assert!(matches(document, "ni hao ma", "full", false, 2).unwrap());
        assert!(matches("before ni hao ma after", "ni hao ma", "full", false, 0).unwrap());
        assert!(!matches("ni hao ma", "ma ni", "full", false, 20).unwrap());
    }

    #[test]
    fn matcher_considers_alternative_starts_when_the_earliest_start_exhausts_its_budget() {
        assert!(matches("ni skip ni hao", "ni hao", "full", false, 0).unwrap());
        assert!(matches("ni skip hao ni hao ma", "ni hao ma", "full", false, 0).unwrap());
    }

    #[test]
    fn token_boundaries_prevent_prefix_wildcards_from_crossing_document_tokens() {
        assert!(!matches("xi other an", "xi an", "compat", false, 0).unwrap());
        assert!(matches("xi other an", "xi an", "compat", false, 1).unwrap());
        assert!(!matches("xian", "xi an", "compat", false, 10).unwrap());
        assert_eq!(
            phrase_regex("xi an", "compat", false, 0).unwrap(),
            "(^| )xi[^ ]* an[^ ]*($| )"
        );
        assert!(phrase_regex("ni hao", "full", false, 1).is_err());
    }

    #[test]
    fn generated_alternatives_require_the_upstream_pipe_boundaries() {
        assert!(matches("|zhong|chong| guo", "chong guo", "full", true, 0).unwrap());
        assert!(!matches("|zhong|chongqing| guo", "chong guo", "full", true, 0).unwrap());
        assert!(matches("|zhong|chongqing| guo", "ch g", "initials", true, 0).unwrap());
        assert!(!matches("zhong guo", "zhong guo", "compat", true, 0).unwrap());
        assert!(matches("|zhong| |guo|", "zhong guo", "compat", true, 0).unwrap());
    }

    #[test]
    fn unsupported_queries_fail_closed_and_compat_has_the_same_resource_limits() {
        assert!(!matches("ni hao", "你好", "compat", false, 0).unwrap());
        assert_eq!(phrase_regex("", "full", false, 0).unwrap(), "a^");
        assert!(
            patterns(&"b".repeat(65), "compat", false)
                .unwrap()
                .is_empty()
        );
        assert!(
            patterns(&format!("{}ni", " ".repeat(255)), "compat", false)
                .unwrap()
                .is_empty()
        );
        assert!(matches("ni hao", "ni hao", "full", false, -1).is_err());
        assert!(patterns("ni", "unknown", false).is_err());
    }
}
