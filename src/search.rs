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
use crate::romanize;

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
    if value.len() > MAX_INPUT_SCALARS
        && value.chars().take(MAX_INPUT_SCALARS + 1).count() > MAX_INPUT_SCALARS
    {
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
    let mut out = String::new();
    phrase_regex_into(value, mode, generated, slope, &mut out)?;
    Ok(out)
}

fn write_bounded_pattern(pattern: &str, out: &mut String) {
    let bytes = pattern.as_bytes();
    if !bytes.contains(&b'*') {
        out.push_str(pattern);
        return;
    }
    let mut i = 0usize;
    let mut copy_from = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"[^|]*") {
            out.push_str(&pattern[copy_from..i]);
            out.push_str("[^| ]*");
            i += 5;
            copy_from = i;
        } else if bytes[i..].starts_with(b".*") {
            out.push_str(&pattern[copy_from..i]);
            out.push_str("[^ ]*");
            i += 2;
            copy_from = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&pattern[copy_from..]);
}

pub(crate) fn phrase_regex_into(
    value: &str,
    mode: &str,
    generated: bool,
    slope: i32,
    out: &mut String,
) -> Result<(), String> {
    validate_slope(slope)?;
    if slope != 0 {
        return Err("phrase regex helpers support slope 0 only; use pinyin_matches for a positive total skipped-token budget".to_string());
    }
    let patterns = patterns(value, mode, generated)?;
    out.clear();
    if patterns.is_empty() {
        out.push_str("a^");
        return Ok(());
    }
    out.push_str("(^| )");
    for (idx, pattern) in patterns.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        write_bounded_pattern(pattern, out);
    }
    out.push_str("($| )");
    Ok(())
}

/// Build a DuckDB RE2-compatible contiguous phrase regex for positional initials.
///
/// Accepts ASCII/fullwidth initials or Han text (via `pinyin_initials_query_tokens`).
/// Empty queries produce `a^`, which cannot match. Only slope 0 is supported.
pub fn initials_phrase_regex(query: &str, slope: i32) -> Result<String, String> {
    let mut scratch = romanize::Scratch::default();
    let mut tokens = Vec::new();
    let mut out = String::new();
    initials_phrase_regex_into(query, slope, &mut scratch, &mut tokens, &mut out)?;
    Ok(out)
}

pub(crate) fn initials_phrase_regex_into(
    query: &str,
    slope: i32,
    scratch: &mut romanize::Scratch,
    tokens: &mut Vec<String>,
    out: &mut String,
) -> Result<(), String> {
    validate_slope(slope)?;
    if slope != 0 {
        return Err(
            "phrase regex helpers support slope 0 only; use pinyin_matches for a positive total skipped-token budget"
                .to_string(),
        );
    }
    out.clear();
    romanize::initials_query_tokens_into(query, scratch, tokens);
    if tokens.is_empty() {
        out.push_str("a^");
        return Ok(());
    }
    out.push_str("(^| )");
    for (idx, token) in tokens.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push_str(token);
    }
    out.push_str("($| )");
    Ok(())
}

fn validate_slope(slope: i32) -> Result<usize, String> {
    usize::try_from(slope).map_err(|_| "pinyin phrase slope must be nonnegative".to_string())
}

enum TokenPattern {
    Exact(String),
    Prefix(String),
    GeneratedExact { value: String, pipe_value: String },
    GeneratedPrefix { prefix: String, pipe_prefix: String },
    LegacyGeneratedPrefix { pipe_prefix: String },
}

impl TokenPattern {
    // Only parser-generated patterns reach this conversion. The parser emits
    // alphabetic literals and these five fixed pattern forms, never user regex.
    fn from_pattern(pattern: String) -> Self {
        if let Some(prefix) = pattern
            .strip_prefix(r".*\|")
            .and_then(|tail| tail.strip_suffix(".*"))
        {
            Self::LegacyGeneratedPrefix {
                pipe_prefix: format!("|{prefix}"),
            }
        } else if let Some(group) = pattern
            .strip_prefix('(')
            .and_then(|tail| tail.strip_suffix(')'))
        {
            let (plain, _) = group
                .split_once(r"|.*\|")
                .expect("upstream generated pattern grammar");
            if let Some(prefix) = plain.strip_suffix(".*") {
                Self::GeneratedPrefix {
                    prefix: prefix.to_string(),
                    pipe_prefix: format!("|{prefix}"),
                }
            } else {
                Self::GeneratedExact {
                    value: plain.to_string(),
                    pipe_value: format!("|{plain}|"),
                }
            }
        } else if let Some(prefix) = pattern.strip_suffix(".*") {
            Self::Prefix(prefix.to_string())
        } else {
            Self::Exact(pattern)
        }
    }

    /// Substring guaranteed to appear in any matching token (and therefore in the input stream).
    #[inline]
    fn required_substring(&self) -> &str {
        match self {
            Self::Exact(value) => value,
            Self::Prefix(prefix) => prefix,
            Self::LegacyGeneratedPrefix { pipe_prefix } => pipe_prefix,
            Self::GeneratedExact { value, .. } => value,
            Self::GeneratedPrefix { prefix, .. } => prefix,
        }
    }

    #[inline]
    fn matches(&self, token: &str) -> bool {
        match self {
            Self::Exact(value) => token == value,
            Self::Prefix(prefix) => token.starts_with(prefix),
            Self::LegacyGeneratedPrefix { pipe_prefix } => token.contains(pipe_prefix.as_str()),
            Self::GeneratedExact { value, pipe_value } => {
                token == value || token.contains(pipe_value.as_str())
            }
            Self::GeneratedPrefix {
                prefix,
                pipe_prefix,
            } => {
                if token.starts_with(prefix.as_str()) {
                    return true;
                }
                let mut rest = token;
                while let Some(pos) = rest.find(pipe_prefix.as_str()) {
                    let after = &rest[pos + pipe_prefix.len()..];
                    if after.contains('|') {
                        return true;
                    }
                    rest = after;
                }
                false
            }
        }
    }
}

#[inline(always)]
fn is_ascii_whitespace_byte(byte: u8) -> bool {
    byte == b' ' || (0x09..=0x0D).contains(&byte)
}

#[inline(always)]
fn find_ascii(haystack: &str, needle: &str) -> Option<usize> {
    let nb = needle.as_bytes();
    let first = nb[0] as char;
    if nb.len() == 1 {
        return haystack.find(first);
    }
    let bytes = haystack.as_bytes();
    let limit = bytes.len().checked_sub(nb.len())?;
    let rest = &nb[1..];
    let mut pos = 0usize;
    while pos <= limit {
        let rel = haystack[pos..].find(first)?;
        let idx = pos + rel;
        if idx > limit {
            return None;
        }
        if &bytes[idx + 1..idx + nb.len()] == rest {
            return Some(idx);
        }
        pos = idx + 1;
    }
    None
}

#[inline(always)]
fn is_token_start(value: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    let prev = value.as_bytes()[pos - 1];
    if prev < 0x80 {
        is_ascii_whitespace_byte(prev)
    } else {
        value[..pos]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace)
    }
}

#[inline(always)]
fn is_token_end(value: &str, end: usize) -> bool {
    let bytes = value.as_bytes();
    if end == bytes.len() {
        return true;
    }
    let next = bytes[end];
    if next < 0x80 {
        is_ascii_whitespace_byte(next)
    } else {
        value[end..].chars().next().is_some_and(char::is_whitespace)
    }
}

#[inline(always)]
fn skip_to_ws(value: &str, mut pos: usize) -> usize {
    let bytes = value.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if b < 0x80 {
            if is_ascii_whitespace_byte(b) {
                return pos;
            }
            pos += 1;
        } else {
            for (offset, ch) in value[pos..].char_indices() {
                if ch.is_whitespace() {
                    return pos + offset;
                }
            }
            return bytes.len();
        }
    }
    pos
}

#[inline(always)]
fn skip_ws(value: &str, mut pos: usize) -> usize {
    let bytes = value.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if b < 0x80 {
            if !is_ascii_whitespace_byte(b) {
                return pos;
            }
            pos += 1;
        } else {
            for (offset, ch) in value[pos..].char_indices() {
                if !ch.is_whitespace() {
                    return pos + offset;
                }
            }
            return bytes.len();
        }
    }
    pos
}

#[inline]
fn matches_single_exact(exact: &str, value: &str) -> bool {
    let mut search_pos = 0usize;
    while let Some(rel) = find_ascii(&value[search_pos..], exact) {
        let idx = search_pos + rel;
        let end = idx + exact.len();
        if is_token_start(value, idx) && is_token_end(value, end) {
            return true;
        }
        search_pos = end;
    }
    false
}

#[inline]
fn matches_single_prefix(prefix: &str, value: &str) -> bool {
    let mut search_pos = 0usize;
    while let Some(rel) = find_ascii(&value[search_pos..], prefix) {
        let idx = search_pos + rel;
        if is_token_start(value, idx) {
            return true;
        }
        search_pos = idx + prefix.len();
    }
    false
}

fn matches_contiguous_plain(patterns: &[TokenPattern], value: &str) -> bool {
    let (pat0, pat0_is_prefix) = match &patterns[0] {
        TokenPattern::Exact(s) => (s.as_str(), false),
        TokenPattern::Prefix(s) => (s.as_str(), true),
        _ => unreachable!(),
    };
    let bytes = value.as_bytes();
    let len = bytes.len();
    let rest = &patterns[1..];
    let mut search_pos = 0usize;

    while let Some(rel) = find_ascii(&value[search_pos..], pat0) {
        let idx = search_pos + rel;
        let after0 = idx + pat0.len();
        search_pos = after0;

        if !is_token_start(value, idx) {
            continue;
        }
        let mut cursor = if pat0_is_prefix {
            skip_to_ws(value, after0)
        } else {
            if !is_token_end(value, after0) {
                continue;
            }
            after0
        };

        let mut matched_all = true;
        for (pat_idx, pat) in rest.iter().enumerate() {
            cursor = skip_ws(value, cursor);
            if cursor >= len {
                return false;
            }
            match pat {
                TokenPattern::Exact(expected) => {
                    let end = cursor + expected.len();
                    if end > len
                        || &bytes[cursor..end] != expected.as_bytes()
                        || !is_token_end(value, end)
                    {
                        matched_all = false;
                        break;
                    }
                    cursor = end;
                }
                TokenPattern::Prefix(expected) => {
                    let expected_bytes = expected.as_bytes();
                    if expected_bytes.len() == 1 {
                        if bytes[cursor] != expected_bytes[0] {
                            matched_all = false;
                            break;
                        }
                        if pat_idx + 1 < rest.len() {
                            cursor = skip_to_ws(value, cursor + 1);
                        }
                    } else {
                        let end = cursor + expected_bytes.len();
                        if end > len || &bytes[cursor..end] != expected_bytes {
                            matched_all = false;
                            break;
                        }
                        if pat_idx + 1 < rest.len() {
                            cursor = skip_to_ws(value, end);
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        if matched_all {
            return true;
        }
    }
    false
}

#[inline]
fn for_each_token(value: &str, mut visit: impl FnMut(&str) -> bool) -> bool {
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        while i < len {
            let b = bytes[i];
            if b < 0x80 {
                if !is_ascii_whitespace_byte(b) {
                    break;
                }
                i += 1;
            } else {
                for token in value[i..].split_whitespace() {
                    if visit(token) {
                        return true;
                    }
                }
                return false;
            }
        }
        if i == len {
            break;
        }
        let start = i;
        while i < len {
            let b = bytes[i];
            if b < 0x80 {
                if is_ascii_whitespace_byte(b) {
                    break;
                }
                i += 1;
            } else {
                for token in value[start..].split_whitespace() {
                    if visit(token) {
                        return true;
                    }
                }
                return false;
            }
        }
        if visit(&value[start..i]) {
            return true;
        }
    }
    false
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum FastMatcher {
    General,
    SingleExact,
    SinglePrefix,
    ContiguousPlain,
}

fn is_plain_ascii_token(pattern: &TokenPattern) -> bool {
    match pattern {
        TokenPattern::Exact(s) | TokenPattern::Prefix(s) => {
            !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase())
        }
        _ => false,
    }
}

pub(crate) struct CompiledQuery {
    patterns: Vec<TokenPattern>,
    budget: u32,
    prefilter: Option<String>,
    prefilter2: Option<String>,
    fast_matcher: FastMatcher,
}

impl CompiledQuery {
    pub(crate) fn compile(
        query: &str,
        mode: &str,
        generated: bool,
        slope: i32,
    ) -> Result<Self, String> {
        let budget = u32::try_from(validate_slope(slope)?).expect("slope fits in u32");
        let patterns: Vec<TokenPattern> = patterns(query, mode, generated)?
            .into_iter()
            .map(TokenPattern::from_pattern)
            .collect();
        let all_plain = !patterns.is_empty() && patterns.iter().all(is_plain_ascii_token);
        let fast_matcher = if all_plain && patterns.len() == 1 {
            match &patterns[0] {
                TokenPattern::Exact(_) => FastMatcher::SingleExact,
                TokenPattern::Prefix(_) => FastMatcher::SinglePrefix,
                _ => FastMatcher::General,
            }
        } else if all_plain && budget == 0 {
            FastMatcher::ContiguousPlain
        } else {
            FastMatcher::General
        };
        let mut best_prefilter: Option<&str> = None;
        for pattern in &patterns {
            let needle = pattern.required_substring();
            if needle.len() >= 2 && best_prefilter.is_none_or(|prev| needle.len() > prev.len()) {
                best_prefilter = Some(needle);
            }
        }
        let mut second_prefilter: Option<&str> = None;
        if let Some(best) = best_prefilter {
            for pattern in &patterns {
                let needle = pattern.required_substring();
                if needle.len() >= 2
                    && !best.contains(needle)
                    && second_prefilter.is_none_or(|sec| needle.len() > sec.len())
                {
                    second_prefilter = Some(needle);
                }
            }
        }
        let prefilter = best_prefilter.map(str::to_string);
        let prefilter2 = second_prefilter.map(str::to_string);
        Ok(Self {
            patterns,
            budget,
            prefilter,
            prefilter2,
            fast_matcher,
        })
    }

    #[cfg(any(feature = "extension", feature = "catalog", test))]
    #[inline(always)]
    pub(crate) fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    #[inline]
    pub(crate) fn matches(&self, value: &str) -> bool {
        let len = self.patterns.len();
        if len == 0 {
            return false;
        }
        if let Some(needle) = &self.prefilter
            && !value.contains(needle.as_str())
        {
            return false;
        }
        if let Some(needle) = &self.prefilter2
            && !value.contains(needle.as_str())
        {
            return false;
        }
        match self.fast_matcher {
            FastMatcher::SingleExact => {
                let TokenPattern::Exact(exact) = &self.patterns[0] else {
                    unreachable!()
                };
                return matches_single_exact(exact, value);
            }
            FastMatcher::SinglePrefix => {
                let TokenPattern::Prefix(prefix) = &self.patterns[0] else {
                    unreachable!()
                };
                return matches_single_prefix(prefix, value);
            }
            FastMatcher::ContiguousPlain => {
                return matches_contiguous_plain(&self.patterns, value);
            }
            FastMatcher::General => {}
        }
        if len == 1 {
            let first = &self.patterns[0];
            return for_each_token(value, |token| first.matches(token));
        }
        if self.budget == 0 {
            // Bit k (1 <= k < len <= 64) indicates k tokens matched so far.
            let mut mask: u64 = 0;
            return for_each_token(value, |token| {
                let mut next_mask: u64 = 0;
                let mut active = mask;
                while active != 0 {
                    let matched = active.trailing_zeros() as usize;
                    active &= active - 1;
                    if self.patterns[matched].matches(token) {
                        if matched + 1 == len {
                            return true;
                        }
                        next_mask |= 1u64 << (matched + 1);
                    }
                }
                if self.patterns[0].matches(token) {
                    next_mask |= 1u64 << 1;
                }
                mask = next_mask;
                false
            });
        }

        // Stack-allocated DP with active-state bitmask (len <= MAX_OUTPUT_TOKENS == 64).
        // Slot k is only read when bit k is set in the corresponding mask.
        let mut costs = [0u32; MAX_OUTPUT_TOKENS];
        let mut next = [0u32; MAX_OUTPUT_TOKENS];
        let mut active_mask: u64 = 0;
        let budget = self.budget;
        for_each_token(value, |token| {
            let mut next_mask: u64 = 0;
            let mut active = active_mask;
            while active != 0 {
                let matched = active.trailing_zeros() as usize;
                active &= active - 1;
                let cost = costs[matched];
                if self.patterns[matched].matches(token) {
                    if matched + 1 == len {
                        return true;
                    }
                    let idx = matched + 1;
                    let bit = 1u64 << idx;
                    if (next_mask & bit) == 0 || cost < next[idx] {
                        next[idx] = cost;
                        next_mask |= bit;
                    }
                }
                if cost < budget {
                    let skipped = cost + 1;
                    let bit = 1u64 << matched;
                    if (next_mask & bit) == 0 || skipped < next[matched] {
                        next[matched] = skipped;
                        next_mask |= bit;
                    }
                }
            }
            if self.patterns[0].matches(token) {
                next[1] = 0;
                next_mask |= 1u64 << 1;
            }
            std::mem::swap(&mut costs, &mut next);
            active_mask = next_mask;
            false
        })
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
    Ok(CompiledQuery::compile(query, mode, generated, slope)?.matches(value))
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

    #[test]
    fn compiled_query_handles_max_tokens_and_whitespace_variants() {
        let tokens = vec!["ni"; MAX_OUTPUT_TOKENS];
        let query = tokens.join(" ");
        let compiled = CompiledQuery::compile(&query, "full", false, 0).unwrap();
        assert!(compiled.matches(&query));
        assert!(!compiled.matches(&vec!["ni"; MAX_OUTPUT_TOKENS - 1].join(" ")));

        let compiled_slop = CompiledQuery::compile(&query, "full", false, 1).unwrap();
        assert!(compiled_slop.matches(&format!(
            "ni skip {}",
            vec!["ni"; MAX_OUTPUT_TOKENS - 1].join(" ")
        )));

        // ASCII vertical tab and Unicode whitespace both split tokens identically to split_whitespace.
        let ws = CompiledQuery::compile("ni hao", "full", false, 0).unwrap();
        assert!(ws.matches("ni\x0Bhao"));
        assert!(ws.matches("ni\u{2003}hao"));

        // Generated prefix ignores trailing unmatched pipes and finds later enclosed alternatives.
        let gen_prefix = CompiledQuery::compile("an", "autocomplete", true, 0).unwrap();
        assert!(gen_prefix.matches("|bo|ang|"));
        assert!(!gen_prefix.matches("|bo|ang"));
        assert!(gen_prefix.matches("|an|bo|"));
    }

    #[test]
    fn fast_matcher_handles_overlaps_and_unicode_boundaries() {
        let whh = CompiledQuery::compile("whh", "compat", false, 0).unwrap();
        assert!(whh.matches("w w h h"));
        assert!(whh.matches("wu wu han huang he"));
        assert!(!whh.matches("aw h h"));
        assert!(whh.matches("wu\t\x0Bhan\u{2003}huang"));
        assert!(!whh.matches("中w h h"));
        assert!(whh.matches("中\u{2003}w h h"));

        let cqyh = CompiledQuery::compile("cqyh", "initials", false, 0).unwrap();
        assert!(cqyh.matches("c c q y h"));
        assert!(cqyh.matches("cc c q y h"));
        assert!(!cqyh.matches("c q y"));

        let single_w = CompiledQuery::compile("w", "initials", false, 0).unwrap();
        assert!(!single_w.matches("中w"));
        assert!(single_w.matches("中\u{2003}w"));
        assert!(!single_w.matches("aw"));
        assert!(single_w.matches("a\x0Bw"));

        let single_exact = CompiledQuery::compile("xi", "full", false, 0).unwrap();
        assert!(single_exact.matches("xixi xi"));
        assert!(!single_exact.matches("xixi"));
        assert!(!single_exact.matches("xi中"));
        assert!(!single_exact.matches("中xi"));
        assert!(single_exact.matches("中\u{2003}xi\u{2003}中"));
        assert!(single_exact.matches("a\x0Bxi\x0Cb"));

        let xian = CompiledQuery::compile("xi'an", "full", false, 0).unwrap();
        assert!(xian.matches("xi xi an"));
        assert!(!xian.matches("xin an"));
        assert!(xian.matches("xi\x0B\u{2003}an"));
        assert!(!xian.matches("xi an中"));
        assert!(!xian.matches("a中"));
        assert!(!xian.matches("ax中"));
        assert!(!xian.matches("x中x"));
        assert!(!xian.matches("中x"));
        assert!(xian.matches("x中 xi an"));

        let mut out = String::new();
        phrase_regex_into("an lv", "full", true, 0, &mut out).unwrap();
        assert_eq!(out, phrase_regex("an lv", "full", true, 0).unwrap());
        phrase_regex_into("ch g", "initials", true, 0, &mut out).unwrap();
        assert_eq!(out, phrase_regex("ch g", "initials", true, 0).unwrap());
        assert!(
            CompiledQuery::compile("ni!hao", "compat", false, 0)
                .unwrap()
                .is_empty()
        );
        assert!(
            !CompiledQuery::compile("xi'an", "full", false, 0)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn initials_phrase_regex_formats_contiguous_tokens_and_validates_slope() {
        assert_eq!(
            initials_phrase_regex("ZGYH", 0).unwrap(),
            "(^| )z g y h($| )"
        );
        assert_eq!(
            initials_phrase_regex("中国银行", 0).unwrap(),
            "(^| )z g y h($| )"
        );
        assert_eq!(
            initials_phrase_regex("二〇〇八", 0).unwrap(),
            "(^| )e l l b($| )"
        );
        assert_eq!(initials_phrase_regex("", 0).unwrap(), "a^");
        assert_eq!(initials_phrase_regex("!!!", 0).unwrap(), "a^");
        assert!(initials_phrase_regex("zgyh", 1).is_err());
        assert!(initials_phrase_regex("zgyh", -1).is_err());
    }
}
