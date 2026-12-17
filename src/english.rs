//! English normalization, Latin diacritic/fullwidth folding, and Snowball Porter2 stemming.
//!
//! Ported from pg_pinyin v0.0.11 with reusable scratch buffers for zero-allocation hot paths.

use unicode_normalization::UnicodeNormalization;

#[derive(Default)]
pub(crate) struct EnglishScratch {
    folded: String,
    bytes: Vec<u8>,
}

#[inline]
fn is_vowel(byte: u8) -> bool {
    matches!(byte, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

#[inline]
fn is_double(bytes: &[u8]) -> bool {
    if bytes.len() < 2 {
        return false;
    }
    let a = bytes[bytes.len() - 2];
    let b = bytes[bytes.len() - 1];
    a == b
        && matches!(
            a,
            b'b' | b'd' | b'f' | b'g' | b'm' | b'n' | b'p' | b'r' | b't'
        )
}

#[inline]
fn is_li_ending(byte: u8) -> bool {
    matches!(
        byte,
        b'c' | b'd' | b'e' | b'g' | b'h' | b'k' | b'm' | b'n' | b'r' | b't'
    )
}

#[inline]
fn has_vowel(bytes: &[u8]) -> bool {
    bytes.iter().any(|&byte| is_vowel(byte))
}

fn ends_with_short_syllable(bytes: &[u8]) -> bool {
    let len = bytes.len();
    if len == 2 {
        return is_vowel(bytes[0]) && !is_vowel(bytes[1]);
    }
    if len >= 3 {
        let c1 = bytes[len - 3];
        let v = bytes[len - 2];
        let c2 = bytes[len - 1];
        return !is_vowel(c1) && is_vowel(v) && !is_vowel(c2) && !matches!(c2, b'w' | b'x' | b'Y');
    }
    false
}

#[inline]
fn is_short_word(bytes: &[u8], r1: usize) -> bool {
    r1 >= bytes.len() && ends_with_short_syllable(bytes)
}

fn find_region(bytes: &[u8], start: usize) -> usize {
    let mut idx = start;
    while idx < bytes.len() && !is_vowel(bytes[idx]) {
        idx += 1;
    }
    while idx < bytes.len() && is_vowel(bytes[idx]) {
        idx += 1;
    }
    if idx < bytes.len() {
        idx + 1
    } else {
        bytes.len()
    }
}

fn compute_r1_r2(bytes: &[u8]) -> (usize, usize) {
    let r1 = if bytes.starts_with(b"gener") {
        5
    } else if bytes.starts_with(b"commun") {
        6
    } else if bytes.starts_with(b"arsen") {
        5
    } else {
        find_region(bytes, 0)
    };
    let r2 = find_region(bytes, r1);
    (r1, r2)
}

/// In-place Snowball English (Porter2) stemmer operating on an ASCII lowercase byte buffer.
fn porter2_stem_bytes_in_place(word: &mut Vec<u8>) {
    // Trim leading apostrophes if called directly with them.
    if word.first() == Some(&b'\'') {
        let leading = word.iter().take_while(|&&b| b == b'\'').count();
        word.drain(..leading);
    }
    if word.len() <= 2
        || !word
            .iter()
            .all(|&byte| byte.is_ascii_lowercase() || byte == b'\'')
    {
        return;
    }

    match word.as_slice() {
        b"skis" => {
            word.clear();
            word.extend_from_slice(b"ski");
            return;
        }
        b"skies" => {
            word.clear();
            word.extend_from_slice(b"sky");
            return;
        }
        b"dying" => {
            word.clear();
            word.extend_from_slice(b"die");
            return;
        }
        b"lying" => {
            word.clear();
            word.extend_from_slice(b"lie");
            return;
        }
        b"tying" => {
            word.clear();
            word.extend_from_slice(b"tie");
            return;
        }
        b"idly" => {
            word.clear();
            word.extend_from_slice(b"idl");
            return;
        }
        b"gently" => {
            word.clear();
            word.extend_from_slice(b"gentl");
            return;
        }
        b"ugly" => {
            word.clear();
            word.extend_from_slice(b"ugli");
            return;
        }
        b"early" => {
            word.clear();
            word.extend_from_slice(b"earli");
            return;
        }
        b"only" => {
            word.clear();
            word.extend_from_slice(b"onli");
            return;
        }
        b"singly" => {
            word.clear();
            word.extend_from_slice(b"singl");
            return;
        }
        b"sky" | b"news" | b"howe" | b"atlas" | b"cosmos" | b"bias" | b"andes" => {
            return;
        }
        _ => {}
    }

    // Mark initial 'y' and post-vowel 'y' as consonant 'Y'.
    let mut marked_y = false;
    if word[0] == b'y' {
        word[0] = b'Y';
        marked_y = true;
    }
    for idx in 1..word.len() {
        if word[idx] == b'y' && is_vowel(word[idx - 1]) {
            word[idx] = b'Y';
            marked_y = true;
        }
    }

    let (r1, r2) = compute_r1_r2(word);

    // Step 0: remove possessive/trailing apostrophe forms.
    if let Some(&last) = word.last() {
        if last == b'\'' {
            if word.ends_with(b"'s'") {
                word.truncate(word.len() - 3);
            } else {
                word.truncate(word.len() - 1);
            }
        } else if last == b's' && word.len() >= 2 && word[word.len() - 2] == b'\'' {
            word.truncate(word.len() - 2);
        }
    }

    // Step 1a
    if word.ends_with(b"sses") {
        word.truncate(word.len() - 2);
    } else if word.ends_with(b"ied") || word.ends_with(b"ies") {
        let stem_len = word.len() - 3;
        word.truncate(stem_len);
        if stem_len > 1 {
            word.push(b'i');
        } else {
            word.extend_from_slice(b"ie");
        }
    } else if word.ends_with(b"us") || word.ends_with(b"ss") {
        // Leave unchanged.
    } else if word.ends_with(b"s") && word.len() >= 3 && has_vowel(&word[..word.len() - 2]) {
        word.pop();
    }

    // Post-Step-1a invariants.
    match word.as_slice() {
        b"inning" | b"outing" | b"canning" | b"herring" | b"earring" | b"proceed" | b"exceed"
        | b"succeed" => {
            return;
        }
        _ => {}
    }

    // Step 1b
    if word.ends_with(b"eedly") {
        let stem_len = word.len() - 5;
        if stem_len >= r1 {
            word.truncate(stem_len);
            word.extend_from_slice(b"ee");
        }
    } else if word.ends_with(b"eed") {
        let stem_len = word.len() - 3;
        if stem_len >= r1 {
            word.truncate(stem_len);
            word.extend_from_slice(b"ee");
        }
    } else {
        let matched_len = if word.ends_with(b"ingly") {
            Some(5)
        } else if word.ends_with(b"edly") {
            Some(4)
        } else if word.ends_with(b"ing") {
            Some(3)
        } else if word.ends_with(b"ed") {
            Some(2)
        } else {
            None
        };
        if let Some(suffix_len) = matched_len {
            let stem_len = word.len() - suffix_len;
            if has_vowel(&word[..stem_len]) {
                word.truncate(stem_len);
                if word.ends_with(b"at") || word.ends_with(b"bl") || word.ends_with(b"iz") {
                    word.push(b'e');
                } else if is_double(word) {
                    word.pop();
                } else if is_short_word(word, r1) {
                    word.push(b'e');
                }
            }
        }
    }

    // Step 1c
    if word.len() > 2 && matches!(word.last(), Some(b'y' | b'Y')) && !is_vowel(word[word.len() - 2])
    {
        let last = word.len() - 1;
        word[last] = b'i';
    }

    // Step 2 (ordered longest-first for matching).
    if let Some(&last) = word.last() {
        let candidates: &[(&[u8], &[u8])] = match last {
            b'l' => &[(b"ational", b"ate"), (b"tional", b"tion")],
            b'n' => &[(b"ization", b"ize"), (b"ation", b"ate")],
            b's' => &[
                (b"iveness", b"ive"),
                (b"fulness", b"ful"),
                (b"ousness", b"ous"),
            ],
            b'i' => &[
                (b"biliti", b"ble"),
                (b"lessli", b"less"),
                (b"entli", b"ent"),
                (b"aliti", b"al"),
                (b"ousli", b"ous"),
                (b"iviti", b"ive"),
                (b"fulli", b"ful"),
                (b"enci", b"ence"),
                (b"anci", b"ance"),
                (b"abli", b"able"),
                (b"alli", b"al"),
                (b"bli", b"ble"),
                (b"ogi", b"og"),
                (b"li", b""),
            ],
            b'm' => &[(b"alism", b"al")],
            b'r' => &[(b"izer", b"ize"), (b"ator", b"ate")],
            _ => &[],
        };
        for &(suffix, replacement) in candidates {
            if word.ends_with(suffix) {
                let stem_len = word.len() - suffix.len();
                if stem_len >= r1 {
                    if suffix == b"ogi" {
                        if stem_len > 0 && word[stem_len - 1] == b'l' {
                            word.truncate(stem_len);
                            word.extend_from_slice(replacement);
                        }
                    } else if suffix == b"li" {
                        if stem_len > 0 && is_li_ending(word[stem_len - 1]) {
                            word.truncate(stem_len);
                        }
                    } else {
                        word.truncate(stem_len);
                        word.extend_from_slice(replacement);
                    }
                }
                break;
            }
        }
    }

    // Step 3 (longest-first).
    if let Some(&last) = word.last() {
        let candidates: &[(&[u8], &[u8], bool)] = match last {
            b'l' => &[
                (b"ational", b"ate", false),
                (b"tional", b"tion", false),
                (b"ical", b"ic", false),
                (b"ful", b"", false),
            ],
            b'e' => &[
                (b"icate", b"ic", false),
                (b"alize", b"al", false),
                (b"ative", b"", true),
            ],
            b'i' => &[(b"iciti", b"ic", false)],
            b's' => &[(b"ness", b"", false)],
            _ => &[],
        };
        for &(suffix, replacement, require_r2) in candidates {
            if word.ends_with(suffix) {
                let stem_len = word.len() - suffix.len();
                let region = if require_r2 { r2 } else { r1 };
                if stem_len >= region {
                    word.truncate(stem_len);
                    word.extend_from_slice(replacement);
                }
                break;
            }
        }
    }

    // Step 4 (longest-first; all require R2).
    if let Some(&last) = word.last() {
        let candidates: &[&[u8]] = match last {
            b't' => &[b"ement", b"ment", b"ant", b"ent"],
            b'e' => &[b"ance", b"ence", b"able", b"ible", b"ate", b"ive", b"ize"],
            b'm' => &[b"ism"],
            b'i' => &[b"iti"],
            b's' => &[b"ous"],
            b'n' => &[b"ion"],
            b'l' => &[b"al"],
            b'r' => &[b"er"],
            b'c' => &[b"ic"],
            _ => &[],
        };
        for &suffix in candidates {
            if word.ends_with(suffix) {
                let stem_len = word.len() - suffix.len();
                if stem_len >= r2 {
                    if suffix == b"ion" {
                        if stem_len > 0 && matches!(word[stem_len - 1], b's' | b't') {
                            word.truncate(stem_len);
                        }
                    } else {
                        word.truncate(stem_len);
                    }
                }
                break;
            }
        }
    }

    // Step 5
    if word.ends_with(b"e") {
        let stem_len = word.len() - 1;
        if stem_len >= r2 || (stem_len >= r1 && !ends_with_short_syllable(&word[..stem_len])) {
            word.pop();
        }
    } else if word.ends_with(b"l")
        && word.len() >= 2
        && word.len() > r2
        && word[word.len() - 2] == b'l'
    {
        word.pop();
    }

    // Restore marked 'Y' -> 'y'.
    if marked_y {
        for byte in word.iter_mut() {
            if *byte == b'Y' {
                *byte = b'y';
            }
        }
    }
}

/// Snowball English (Porter2) stemmer for a single normalized ASCII word.
pub fn porter2_stem(input: &str) -> String {
    let trimmed = input.trim_start_matches('\'');
    if trimmed.len() <= 2
        || !trimmed
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'\'')
    {
        return trimmed.to_string();
    }
    let mut word = trimmed.as_bytes().to_vec();
    porter2_stem_bytes_in_place(&mut word);
    String::from_utf8(word).expect("ASCII word")
}

#[inline]
pub fn is_apostrophe(ch: char) -> bool {
    matches!(ch, '\'' | '\u{2018}' | '\u{2019}' | '\u{FF07}')
}

#[inline]
pub fn is_combining_diacritic(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0xFE20..=0xFE2F
    )
}

/// Fold fullwidth ASCII, Latin diacritics, and common Latin ligatures into ASCII lowercase.
pub fn fold_latin_char(ch: char, out: &mut String) -> bool {
    if ch.is_ascii_alphanumeric() {
        out.push(ch.to_ascii_lowercase());
        return true;
    }
    let code = ch as u32;
    match code {
        0xFF10..=0xFF19 => {
            out.push(((code - 0xFF10) as u8 + b'0') as char);
            return true;
        }
        0xFF21..=0xFF3A => {
            out.push(((code - 0xFF21) as u8 + b'a') as char);
            return true;
        }
        0xFF41..=0xFF5A => {
            out.push(((code - 0xFF41) as u8 + b'a') as char);
            return true;
        }
        _ => {}
    }
    match ch {
        'ß' | 'ẞ' => {
            out.push_str("ss");
            return true;
        }
        'æ' | 'Æ' => {
            out.push_str("ae");
            return true;
        }
        'œ' | 'Œ' => {
            out.push_str("oe");
            return true;
        }
        'ø' | 'Ø' => {
            out.push('o');
            return true;
        }
        'đ' | 'Đ' | 'ð' | 'Ð' => {
            out.push('d');
            return true;
        }
        'ł' | 'Ł' => {
            out.push('l');
            return true;
        }
        'þ' | 'Þ' => {
            out.push_str("th");
            return true;
        }
        'ı' => {
            out.push('i');
            return true;
        }
        _ => {}
    }
    if ch.is_alphabetic() {
        let mut pushed = false;
        for lower in ch.to_lowercase() {
            for decomposed in std::iter::once(lower).nfd() {
                if decomposed.is_ascii_alphabetic() {
                    out.push(decomposed.to_ascii_lowercase());
                    pushed = true;
                }
            }
        }
        return pushed;
    }
    false
}

#[inline]
pub fn is_latin_or_alnum_char(ch: char) -> bool {
    let code = ch as u32;
    if code < 0x80 {
        return (code as u8).is_ascii_alphanumeric();
    }
    if matches!(code, 0xFF10..=0xFF19 | 0xFF21..=0xFF3A | 0xFF41..=0xFF5A) {
        return true;
    }
    if matches!(
        ch,
        'ß' | 'ẞ'
            | 'æ'
            | 'Æ'
            | 'œ'
            | 'Œ'
            | 'ø'
            | 'Ø'
            | 'đ'
            | 'Đ'
            | 'ð'
            | 'Ð'
            | 'ł'
            | 'Ł'
            | 'þ'
            | 'Þ'
    ) {
        return true;
    }
    if (0x00C0..=0x024F).contains(&code) || (0x1E00..=0x1EFF).contains(&code) {
        return ch.is_alphabetic();
    }
    false
}

/// Normalize a single Latin/alphanumeric token into `scratch.bytes`, returning its ASCII slice.
pub(crate) fn normalize_english_token_scratch<'a>(
    raw: &'a str,
    stem: bool,
    scratch: &'a mut EnglishScratch,
) -> &'a str {
    let raw_bytes = raw.as_bytes();
    if raw_bytes.is_empty() {
        return "";
    }
    let mut all_ascii_alnum = true;
    let mut has_upper = false;
    let mut has_digit = false;
    for &byte in raw_bytes {
        if byte.is_ascii_lowercase() {
            continue;
        }
        if byte.is_ascii_digit() {
            has_digit = true;
        } else if byte.is_ascii_uppercase() {
            has_upper = true;
        } else {
            all_ascii_alnum = false;
            break;
        }
    }
    if all_ascii_alnum {
        if !has_upper && (!stem || raw_bytes.len() <= 2 || has_digit) {
            return raw;
        }
        scratch.bytes.clear();
        if has_upper {
            scratch
                .bytes
                .extend(raw_bytes.iter().map(u8::to_ascii_lowercase));
        } else {
            scratch.bytes.extend_from_slice(raw_bytes);
        }
        if stem && !has_digit && scratch.bytes.len() > 2 {
            porter2_stem_bytes_in_place(&mut scratch.bytes);
        }
        return std::str::from_utf8(&scratch.bytes).expect("normalized English token is ASCII");
    }

    scratch.bytes.clear();
    scratch.folded.clear();
    for ch in raw.chars() {
        if is_apostrophe(ch) {
            scratch.folded.push('\'');
        } else {
            let _ = fold_latin_char(ch, &mut scratch.folded);
        }
    }
    let trimmed = scratch.folded.trim_matches('\'');
    if trimmed.is_empty() {
        return "";
    }
    let base = if let Some(stem_part) = trimmed.strip_suffix("'s") {
        if !stem_part.is_empty() {
            stem_part
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    for &byte in base.as_bytes() {
        if byte != b'\'' {
            scratch.bytes.push(byte);
        }
    }

    if scratch.bytes.is_empty() {
        return "";
    }
    if stem && scratch.bytes.len() > 2 && scratch.bytes.iter().all(|byte| byte.is_ascii_lowercase())
    {
        porter2_stem_bytes_in_place(&mut scratch.bytes);
    }
    std::str::from_utf8(&scratch.bytes).expect("normalized English token is ASCII")
}

/// Normalize a single Latin/alphanumeric token (with optional possessives/diacritics/stemming).
pub fn normalize_english_token(raw: &str, stem: bool) -> String {
    let mut scratch = EnglishScratch::default();
    normalize_english_token_scratch(raw, stem, &mut scratch).to_string()
}

/// Public helper for `pinyin_english_stem(word)`: normalizes and stems a single English word.
pub fn stem_english_word(word: &str) -> String {
    let mut scratch = EnglishScratch::default();
    normalize_english_token_scratch(word.trim(), true, &mut scratch).to_string()
}

pub(crate) fn stem_english_word_into(word: &str, scratch: &mut EnglishScratch, out: &mut String) {
    out.clear();
    let token = normalize_english_token_scratch(word.trim(), true, scratch);
    out.push_str(token);
}

pub(crate) fn normalize_english_text_into(
    input: &str,
    stem: bool,
    scratch: &mut EnglishScratch,
    out: &mut String,
) {
    out.clear();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    while pos < len {
        let b0 = bytes[pos];
        if (0xE5..=0xE9).contains(&b0) || (b0 == 0xE4 && bytes[pos + 1] >= 0xB8) {
            pos += 3;
            continue;
        }
        let start = pos;
        if b0 < 0x80 {
            pos += 1;
            if !b0.is_ascii_alphanumeric() {
                continue;
            }
        } else {
            let ch = input[pos..].chars().next().expect("valid UTF-8");
            pos += ch.len_utf8();
            if !is_latin_or_alnum_char(ch) {
                continue;
            }
        }
        let mut end = pos;
        while pos < len {
            let nb = bytes[pos];
            if nb < 0x80 {
                if nb.is_ascii_alphanumeric() {
                    pos += 1;
                    end = pos;
                } else if nb == b'\'' {
                    let after_idx = pos + 1;
                    pos = after_idx;
                    if after_idx < len {
                        let ab = bytes[after_idx];
                        let is_next_latin = if ab < 0x80 {
                            ab.is_ascii_alphanumeric()
                        } else {
                            input[after_idx..]
                                .chars()
                                .next()
                                .is_some_and(is_latin_or_alnum_char)
                        };
                        if is_next_latin {
                            end = after_idx;
                            continue;
                        }
                    }
                    break;
                } else {
                    break;
                }
                continue;
            }
            let next_ch = input[pos..].chars().next().expect("valid UTF-8");
            let next_len = next_ch.len_utf8();
            if is_latin_or_alnum_char(next_ch) || is_combining_diacritic(next_ch) {
                pos += next_len;
                end = pos;
            } else if is_apostrophe(next_ch) {
                let after_idx = pos + next_len;
                pos = after_idx;
                if after_idx < len
                    && input[after_idx..]
                        .chars()
                        .next()
                        .is_some_and(is_latin_or_alnum_char)
                {
                    end = after_idx;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        let token = normalize_english_token_scratch(&input[start..end], stem, scratch);
        if !token.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(token);
        }
    }
}

/// Normalize an English/mixed-punctuation string into whitespace-separated tokens.
pub fn normalize_english_text(input: &str, stem: bool) -> String {
    let mut scratch = EnglishScratch::default();
    let mut out = String::with_capacity(input.len());
    normalize_english_text_into(input, stem, &mut scratch, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porter2_canonical_vectors() {
        let cases = [
            ("consign", "consign"),
            ("consigned", "consign"),
            ("consigning", "consign"),
            ("consignment", "consign"),
            ("consist", "consist"),
            ("consisted", "consist"),
            ("consistency", "consist"),
            ("consistent", "consist"),
            ("consistently", "consist"),
            ("consisting", "consist"),
            ("consists", "consist"),
            ("consolation", "consol"),
            ("consolations", "consol"),
            ("consolatory", "consolatori"),
            ("console", "consol"),
            ("consoled", "consol"),
            ("consoles", "consol"),
            ("consolidate", "consolid"),
            ("consolidated", "consolid"),
            ("consolidating", "consolid"),
            ("consoling", "consol"),
            ("consolingly", "consol"),
            ("consols", "consol"),
            ("consonant", "conson"),
            ("running", "run"),
            ("databases", "databas"),
            ("searching", "search"),
            ("connected", "connect"),
            ("connections", "connect"),
            ("studies", "studi"),
            ("studying", "studi"),
            ("cries", "cri"),
            ("ties", "tie"),
            ("skis", "ski"),
            ("skies", "sky"),
            ("dying", "die"),
            ("lying", "lie"),
            ("tying", "tie"),
            ("gently", "gentl"),
            ("only", "onli"),
            ("news", "news"),
            ("atlas", "atlas"),
            ("cosmos", "cosmos"),
            ("inning", "inning"),
            ("proceed", "proceed"),
            ("exceed", "exceed"),
            ("succeed", "succeed"),
            ("generously", "generous"),
            ("communication", "communic"),
            ("arsenal", "arsenal"),
            ("agreed", "agre"),
            ("disabled", "disabl"),
            ("matting", "mat"),
            ("mating", "mate"),
            ("meeting", "meet"),
            ("milling", "mill"),
            ("messing", "mess"),
            ("meetings", "meet"),
            ("hoping", "hope"),
            ("hopping", "hop"),
            ("relational", "relat"),
            ("conditional", "condit"),
            ("rational", "ration"),
            ("valenci", "valenc"),
            ("hesitanci", "hesit"),
            ("digitizer", "digit"),
            ("conformabli", "conform"),
            ("radicalli", "radic"),
            ("differentli", "differ"),
            ("vileli", "vile"),
            ("analogousli", "analog"),
            ("vietnamization", "vietnam"),
            ("predication", "predic"),
            ("operator", "oper"),
            ("feudalism", "feudal"),
            ("decisiveness", "decis"),
            ("hopefulness", "hope"),
            ("callousness", "callous"),
            ("formaliti", "formal"),
            ("sensitiviti", "sensit"),
            ("sensibiliti", "sensibl"),
            ("triplicate", "triplic"),
            ("formative", "format"),
            ("formalize", "formal"),
            ("electriciti", "electr"),
            ("electrical", "electr"),
            ("hopeful", "hope"),
            ("goodness", "good"),
            ("revival", "reviv"),
            ("allowance", "allow"),
            ("inference", "infer"),
            ("airliner", "airlin"),
            ("gyroscopic", "gyroscop"),
            ("adjustable", "adjust"),
            ("defensible", "defens"),
            ("irritant", "irrit"),
            ("replacement", "replac"),
            ("adjustment", "adjust"),
            ("dependent", "depend"),
            ("adoption", "adopt"),
            ("communism", "communism"),
            ("activate", "activ"),
            ("angulariti", "angular"),
            ("homologous", "homolog"),
            ("effective", "effect"),
            ("bowdlerize", "bowdler"),
            ("probate", "probat"),
            ("rate", "rate"),
            ("cease", "ceas"),
            ("controll", "control"),
            ("roll", "roll"),
        ];
        for (word, expected) in cases {
            assert_eq!(porter2_stem(word), expected, "word={word}");
        }
    }

    #[test]
    fn normalizes_diacritics_fullwidth_and_possessives() {
        assert_eq!(
            normalize_english_text("PostgreSQL's Café naïve résumé ＡＢＣ123 running!", true),
            "postgresql cafe naiv resum abc123 run"
        );
        assert_eq!(
            normalize_english_text("PostgreSQL’s Café naïve résumé ＡＢＣ123 running!", false),
            "postgresql cafe naive resume abc123 running"
        );
        assert_eq!(
            normalize_english_text("real-time full_text UTF-8 Straße", true),
            "real time full text utf 8 strass"
        );
        assert_eq!(stem_english_word("Databases"), "databas");
        assert_eq!(stem_english_word("User's"), "user");
        assert_eq!(
            normalize_english_text("Cafe\u{0301}'s nai\u{0308}ve re\u{0301}sume\u{0301}s", true),
            "cafe naiv resum"
        );
        assert_eq!(
            normalize_english_text(
                "Cafe\u{0301}'s nai\u{0308}ve re\u{0301}sume\u{0301}s",
                false
            ),
            "cafe naive resumes"
        );
        assert_eq!(
            normalize_english_text("İstanbul ıstanbul", false),
            "istanbul istanbul"
        );
        assert_eq!(
            normalize_english_text("\u{0301}Cafe\u{0301}", false),
            "cafe"
        );
    }
}
