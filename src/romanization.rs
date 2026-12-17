use crate::english::{self, EnglishScratch};
use crate::frozen_dict::{FrozenCharDict, FrozenWordTrie};
use std::collections::HashMap;
use std::ops::Range;

const CJK_START: u32 = 0x4E00;
const CJK_END: u32 = 0x9FFF;
const CJK_LEN: usize = (CJK_END - CJK_START + 1) as usize;
const NO_ENTRY: u32 = u32::MAX;
const CJK_CHAR_TABLE_THRESHOLD: usize = 256;
const SMALL_CHAR_TABLE_LIMIT: usize = 16;
const CJK_WORD_ROOT_THRESHOLD: usize = 64;
const FILTERED_SHORT_TOKEN_LIMIT: usize = 4;
const ASCII_RUN_TAG: u32 = 0x8000_0000;
const LATIN_RUN_TAG: u32 = 0xC000_0000;
const RUN_INDEX_MASK: u32 = 0x3FFF_FFFF;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Span {
    offset: u32,
    len: u32,
}

impl Span {
    const NONE: Self = Self {
        offset: 0,
        len: NO_ENTRY,
    };

    #[inline]
    fn range(self) -> Range<usize> {
        let start = self.offset as usize;
        start..start + self.len as usize
    }

    #[inline]
    fn slice(self, arena: &str) -> Option<&str> {
        if self.len == NO_ENTRY {
            None
        } else {
            Some(&arena[self.range()])
        }
    }
}

fn append_first_reading(raw: &str, out: &mut String) {
    let mut first = true;
    for part in raw.split_whitespace() {
        if let Some(reading) = part.split('|').find(|piece| !piece.is_empty()) {
            if !first {
                out.push(' ');
            }
            first = false;
            if reading.bytes().all(|byte| !byte.is_ascii_uppercase()) {
                out.push_str(reading);
            } else {
                for ch in reading.chars() {
                    out.push(ch.to_ascii_lowercase());
                }
            }
        }
    }
}

fn push_first_reading(arena: &mut String, raw: &str) -> Span {
    let start = arena.len();
    append_first_reading(raw, arena);
    let len = arena.len() - start;
    let offset = u32::try_from(start).expect("dictionary value arena exceeded u32::MAX");
    let len = u32::try_from(len).expect("dictionary reading exceeded u32::MAX");
    assert!(len != NO_ENTRY, "dictionary reading exceeded limit");
    Span { offset, len }
}

#[derive(Default)]
pub struct CharDictionary {
    cjk: Box<[Span]>,
    small: Box<[(char, Span)]>,
    extra: HashMap<char, Span>,
    arena: String,
    has_ascii: bool,
    has_whitespace: bool,
}

pub struct CharDictionaryBuilder {
    entries: Vec<(char, Span)>,
    arena: String,
    cjk_count: usize,
}

impl CharDictionaryBuilder {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
            arena: String::with_capacity(capacity.saturating_mul(6)),
            cjk_count: 0,
        }
    }

    pub fn insert(&mut self, key: &str, raw_pinyin: &str) {
        let mut chars = key.chars();
        let Some(ch) = chars.next() else {
            return;
        };
        if chars.next().is_some() {
            return;
        }
        let span = push_first_reading(&mut self.arena, raw_pinyin);
        if (CJK_START..=CJK_END).contains(&(ch as u32)) {
            self.cjk_count += 1;
        }
        self.entries.push((ch, span));
    }

    pub fn build(mut self) -> CharDictionary {
        if self.entries.is_empty() {
            return CharDictionary::default();
        }
        let has_ascii = self.entries.iter().any(|&(ch, _)| ch.is_ascii());
        let has_whitespace = self.entries.iter().any(|&(ch, _)| ch.is_whitespace());
        let use_cjk = self.cjk_count >= CJK_CHAR_TABLE_THRESHOLD;
        if !use_cjk && self.entries.len() <= SMALL_CHAR_TABLE_LIMIT {
            let mut small: Vec<(char, Span)> = Vec::with_capacity(self.entries.len());
            for (ch, span) in self.entries {
                if let Some(existing) = small.iter_mut().find(|entry| entry.0 == ch) {
                    existing.1 = span;
                } else {
                    small.push((ch, span));
                }
            }
            self.arena.shrink_to_fit();
            return CharDictionary {
                cjk: Box::default(),
                small: small.into_boxed_slice(),
                extra: HashMap::new(),
                arena: self.arena,
                has_ascii,
                has_whitespace,
            };
        }
        let mut cjk = if use_cjk {
            vec![Span::NONE; CJK_LEN].into_boxed_slice()
        } else {
            Box::default()
        };
        let extra_capacity = if use_cjk {
            self.entries.len().saturating_sub(self.cjk_count)
        } else {
            self.entries.len()
        };
        let mut extra = HashMap::with_capacity(extra_capacity);

        for (ch, span) in self.entries {
            let code = ch as u32;
            if use_cjk && (CJK_START..=CJK_END).contains(&code) {
                cjk[(code - CJK_START) as usize] = span;
            } else {
                extra.insert(ch, span);
            }
        }
        extra.shrink_to_fit();
        self.arena.shrink_to_fit();
        CharDictionary {
            cjk,
            small: Box::default(),
            extra,
            arena: self.arena,
            has_ascii,
            has_whitespace,
        }
    }
}

impl CharDictionary {
    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let iter = pairs.into_iter();
        let (lower, _) = iter.size_hint();
        let mut builder = CharDictionaryBuilder::with_capacity(lower);
        for (key, value) in iter {
            builder.insert(key, value);
        }
        builder.build()
    }

    #[inline]
    pub fn get(&self, ch: char) -> Option<&str> {
        if !self.small.is_empty() {
            for &(key, span) in &self.small {
                if key == ch {
                    return span.slice(&self.arena);
                }
            }
            return None;
        }
        if !self.cjk.is_empty() {
            let code = ch as u32;
            if (CJK_START..=CJK_END).contains(&code) {
                return self.cjk[(code - CJK_START) as usize].slice(&self.arena);
            }
        }
        self.extra.get(&ch).and_then(|span| span.slice(&self.arena))
    }

    #[inline]
    pub fn contains_char(&self, ch: char) -> bool {
        self.get(ch).is_some()
    }

    #[inline(always)]
    pub fn get_cjk(&self, code: u32) -> Option<&str> {
        if !self.cjk.is_empty() {
            return self.cjk[(code - CJK_START) as usize].slice(&self.arena);
        }
        let ch = char::from_u32(code)?;
        self.get(ch)
    }

    #[inline(always)]
    pub fn has_ascii(&self) -> bool {
        self.has_ascii
    }

    #[inline(always)]
    pub fn has_whitespace(&self) -> bool {
        self.has_whitespace
    }
}

#[derive(Clone, Copy)]
struct TrieNode {
    value: Span,
    child_start: u32,
    child_len: u32,
}

impl TrieNode {
    const EMPTY: Self = Self {
        value: Span::NONE,
        child_start: 0,
        child_len: 0,
    };
}

#[derive(Clone, Copy)]
struct TrieEdge {
    ch: char,
    child: u32,
}

#[derive(Default)]
pub struct WordTrie {
    nodes: Vec<TrieNode>,
    edges: Vec<TrieEdge>,
    cjk_roots: Box<[u32]>,
    root_bloom: u64,
    has_ascii_root: bool,
    values: String,
}

#[derive(Clone, Copy)]
struct WordEntry {
    key: Span,
    value: Span,
    seq: u32,
}

pub struct WordTrieBuilder {
    entries: Vec<WordEntry>,
    key_arena: String,
    values: String,
}

impl WordTrieBuilder {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
            key_arena: String::with_capacity(capacity.saturating_mul(9)),
            values: String::with_capacity(capacity.saturating_mul(11)),
        }
    }

    pub fn insert(&mut self, word: &str, raw_pinyin: &str) {
        if word.is_empty() {
            return;
        }
        let key_start = self.key_arena.len();
        self.key_arena.push_str(word);
        let key_offset = u32::try_from(key_start).expect("word key arena exceeded u32::MAX");
        let key_len = u32::try_from(word.len()).expect("word key exceeded u32::MAX");
        assert!(key_len != NO_ENTRY, "word key exceeded limit");
        let value = push_first_reading(&mut self.values, raw_pinyin);
        let seq = u32::try_from(self.entries.len()).expect("word count exceeded u32::MAX");
        self.entries.push(WordEntry {
            key: Span {
                offset: key_offset,
                len: key_len,
            },
            value,
            seq,
        });
    }

    pub fn build(mut self) -> WordTrie {
        if self.entries.is_empty() {
            return WordTrie::default();
        }

        let key_arena = &self.key_arena;
        self.entries.sort_unstable_by(|left, right| {
            key_arena[left.key.range()]
                .cmp(&key_arena[right.key.range()])
                .then_with(|| left.seq.cmp(&right.seq))
        });

        // Preserve last-write-wins semantics when duplicate words are inserted.
        let mut write = 0;
        for read in 0..self.entries.len() {
            let is_last = read + 1 == self.entries.len()
                || key_arena[self.entries[read].key.range()]
                    != key_arena[self.entries[read + 1].key.range()];
            if is_last {
                self.entries[write] = self.entries[read];
                write += 1;
            }
        }
        self.entries.truncate(write);

        let estimated_nodes = self.entries.len().saturating_mul(3) / 2 + 1;
        let mut nodes = Vec::with_capacity(estimated_nodes);
        let mut edges = Vec::with_capacity(estimated_nodes);
        nodes.push(TrieNode::EMPTY);

        let mut queue: Vec<(u32, usize, usize, usize)> = Vec::with_capacity(estimated_nodes);
        queue.push((0, 0, self.entries.len(), 0));
        let mut head = 0;

        while head < queue.len() {
            let (node_idx, mut lo, hi, byte_offset) = queue[head];
            head += 1;

            if key_arena[self.entries[lo].key.range()].len() == byte_offset {
                nodes[node_idx as usize].value = self.entries[lo].value;
                lo += 1;
            }

            let child_start = u32::try_from(edges.len()).expect("word trie edge count overflow");
            let mut i = lo;
            while i < hi {
                let key_i = &key_arena[self.entries[i].key.range()];
                let ch = key_i[byte_offset..]
                    .chars()
                    .next()
                    .expect("trie suffix must be non-empty");
                let next_offset = byte_offset + ch.len_utf8();
                let ch_bytes = &key_i.as_bytes()[byte_offset..next_offset];

                let mut group_end = i + 1;
                while group_end < hi {
                    let key_g = &key_arena[self.entries[group_end].key.range()];
                    if key_g.len() >= next_offset
                        && &key_g.as_bytes()[byte_offset..next_offset] == ch_bytes
                    {
                        group_end += 1;
                    } else {
                        break;
                    }
                }

                let child_idx = u32::try_from(nodes.len()).expect("word trie node count overflow");
                nodes.push(TrieNode::EMPTY);
                edges.push(TrieEdge {
                    ch,
                    child: child_idx,
                });
                queue.push((child_idx, i, group_end, next_offset));
                i = group_end;
            }

            let node = &mut nodes[node_idx as usize];
            node.child_start = child_start;
            node.child_len = (edges.len() as u32) - child_start;
        }

        let root = nodes[0];
        let root_edges =
            &edges[root.child_start as usize..(root.child_start + root.child_len) as usize];
        let mut root_bloom = 0u64;
        let mut has_ascii_root = false;
        for edge in root_edges {
            root_bloom |= 1u64 << ((edge.ch as u32) & 63);
            if edge.ch.is_ascii() {
                has_ascii_root = true;
            }
        }
        let cjk_roots = if root_edges.len() >= CJK_WORD_ROOT_THRESHOLD {
            let mut table = vec![NO_ENTRY; CJK_LEN].into_boxed_slice();
            for edge in root_edges {
                let code = edge.ch as u32;
                if (CJK_START..=CJK_END).contains(&code) {
                    table[(code - CJK_START) as usize] = edge.child;
                }
            }
            table
        } else {
            Box::default()
        };

        nodes.shrink_to_fit();
        edges.shrink_to_fit();
        self.values.shrink_to_fit();

        WordTrie {
            nodes,
            edges,
            cjk_roots,
            root_bloom,
            has_ascii_root,
            values: self.values,
        }
    }
}

impl WordTrie {
    pub fn exact(&self, word: &str) -> Option<&str> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut chars = word.chars();
        let first = chars.next()?;
        let mut node_idx = self.find_root_child(first)?;
        let mut node = self.nodes[node_idx as usize];
        for ch in chars {
            if node.child_len == 0 {
                return None;
            }
            node_idx = self.search_node_edges(node, ch)?;
            node = self.nodes[node_idx as usize];
        }
        node.value.slice(&self.values)
    }

    #[inline]
    pub fn exact_ascii_lowercase(&self, word: &str) -> Option<&str> {
        if !self.has_ascii_root || self.nodes.is_empty() {
            return None;
        }
        let mut bytes = word.bytes();
        let first = bytes.next()?.to_ascii_lowercase() as char;
        let mut node_idx = self.find_root_child(first)?;
        let mut node = self.nodes[node_idx as usize];
        for byte in bytes {
            if node.child_len == 0 {
                return None;
            }
            node_idx = self.search_node_edges(node, byte.to_ascii_lowercase() as char)?;
            node = self.nodes[node_idx as usize];
        }
        node.value.slice(&self.values)
    }

    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let iter = pairs.into_iter();
        let (lower, _) = iter.size_hint();
        let mut builder = WordTrieBuilder::with_capacity(lower);
        for (word, value) in iter {
            builder.insert(word, value);
        }
        builder.build()
    }

    #[inline(always)]
    fn find_root_child(&self, ch: char) -> Option<u32> {
        if (self.root_bloom & (1u64 << ((ch as u32) & 63))) == 0 {
            return None;
        }
        if !self.cjk_roots.is_empty() {
            let code = ch as u32;
            if (CJK_START..=CJK_END).contains(&code) {
                let child = self.cjk_roots[(code - CJK_START) as usize];
                return (child != NO_ENTRY).then_some(child);
            }
        }
        self.search_node_edges(self.nodes[0], ch)
    }

    #[inline(always)]
    fn search_node_edges(&self, node: TrieNode, ch: char) -> Option<u32> {
        let start = node.child_start as usize;
        let slice = &self.edges[start..start + node.child_len as usize];
        if slice.len() <= 8 {
            for edge in slice {
                if edge.ch >= ch {
                    return (edge.ch == ch).then_some(edge.child);
                }
            }
            None
        } else {
            slice
                .binary_search_by_key(&ch, |edge| edge.ch)
                .ok()
                .map(|idx| slice[idx].child)
        }
    }

    #[inline]
    fn longest_match_slice<'a, T, F>(
        &'a self,
        items: &[T],
        mut extract: F,
    ) -> Option<(usize, &'a str)>
    where
        F: FnMut(&T) -> Option<char>,
    {
        let first_item = items.first()?;
        if self.nodes.is_empty() {
            return None;
        }
        let first_ch = extract(first_item)?;
        let mut node_idx = self.find_root_child(first_ch)?;
        let mut node = self.nodes[node_idx as usize];
        let mut best: Option<(usize, &'a str)> = node.value.slice(&self.values).map(|r| (1, r));
        if node.child_len == 0 {
            return best;
        }
        for (offset, item) in items.iter().enumerate().skip(1) {
            let Some(ch) = extract(item) else {
                break;
            };
            let Some(child_idx) = self.search_node_edges(node, ch) else {
                break;
            };
            node_idx = child_idx;
            node = self.nodes[node_idx as usize];
            if let Some(reading) = node.value.slice(&self.values) {
                best = Some((offset + 1, reading));
            }
            if node.child_len == 0 {
                break;
            }
        }
        best
    }

    #[inline]
    fn longest_match_u32(&self, tokens: &[u32]) -> Option<(usize, &str)> {
        let &first_code = tokens.first()?;
        if first_code >= ASCII_RUN_TAG
            || self.nodes.is_empty()
            || (self.root_bloom & (1u64 << (first_code & 63))) == 0
        {
            return None;
        }
        let first_ch = char::from_u32(first_code)?;
        let mut node_idx = self.find_root_child(first_ch)?;
        let mut node = self.nodes[node_idx as usize];
        let mut best: Option<(usize, &str)> = node.value.slice(&self.values).map(|r| (1, r));
        if node.child_len == 0 {
            return best;
        }
        for (offset, &code) in tokens.iter().enumerate().skip(1) {
            if code >= ASCII_RUN_TAG {
                break;
            }
            let Some(ch) = char::from_u32(code) else {
                break;
            };
            let Some(child_idx) = self.search_node_edges(node, ch) else {
                break;
            };
            node_idx = child_idx;
            node = self.nodes[node_idx as usize];
            if let Some(reading) = node.value.slice(&self.values) {
                best = Some((offset + 1, reading));
            }
            if node.child_len == 0 {
                break;
            }
        }
        best
    }
}

pub(crate) trait CharAccess<'a>: Copy {
    fn get_reading(self, ch: char) -> Option<&'a str>;
    fn get_cjk_reading(self, code: u32) -> Option<&'a str>;
    fn has_char(self, ch: char) -> bool;
    fn has_ascii(self) -> bool;
    fn has_whitespace(self) -> bool;
}

impl<'a> CharAccess<'a> for &'a CharDictionary {
    #[inline(always)]
    fn get_reading(self, ch: char) -> Option<&'a str> {
        self.get(ch)
    }

    #[inline(always)]
    fn get_cjk_reading(self, code: u32) -> Option<&'a str> {
        self.get_cjk(code)
    }

    #[inline(always)]
    fn has_char(self, ch: char) -> bool {
        self.contains_char(ch)
    }

    #[inline(always)]
    fn has_ascii(self) -> bool {
        CharDictionary::has_ascii(self)
    }

    #[inline(always)]
    fn has_whitespace(self) -> bool {
        CharDictionary::has_whitespace(self)
    }
}

impl<'a> CharAccess<'a> for FrozenCharDict<'a> {
    #[inline(always)]
    fn get_reading(self, ch: char) -> Option<&'a str> {
        self.get(ch)
    }

    #[inline(always)]
    fn get_cjk_reading(self, code: u32) -> Option<&'a str> {
        self.get_cjk(code)
    }

    #[inline(always)]
    fn has_char(self, ch: char) -> bool {
        self.contains_char(ch)
    }

    #[inline(always)]
    fn has_ascii(self) -> bool {
        FrozenCharDict::has_ascii(&self)
    }

    #[inline(always)]
    fn has_whitespace(self) -> bool {
        FrozenCharDict::has_whitespace(&self)
    }
}

pub(crate) trait WordAccess<'a>: Copy {
    fn longest_match_items<T, F>(self, items: &[T], extract: F) -> Option<(usize, &'a str)>
    where
        F: FnMut(&T) -> Option<char>;
    fn longest_match_u32(self, tokens: &[u32]) -> Option<(usize, &'a str)>;
    fn exact_word(self, word: &str) -> Option<&'a str>;
}

impl<'a> WordAccess<'a> for &'a WordTrie {
    #[inline(always)]
    fn longest_match_items<T, F>(self, items: &[T], extract: F) -> Option<(usize, &'a str)>
    where
        F: FnMut(&T) -> Option<char>,
    {
        self.longest_match_slice(items, extract)
    }

    #[inline(always)]
    fn longest_match_u32(self, tokens: &[u32]) -> Option<(usize, &'a str)> {
        WordTrie::longest_match_u32(self, tokens)
    }

    #[inline(always)]
    fn exact_word(self, word: &str) -> Option<&'a str> {
        self.exact(word)
    }
}

impl<'a> WordAccess<'a> for FrozenWordTrie<'a> {
    #[inline(always)]
    fn longest_match_items<T, F>(self, items: &[T], extract: F) -> Option<(usize, &'a str)>
    where
        F: FnMut(&T) -> Option<char>,
    {
        self.longest_match_slice(items, extract)
    }

    #[inline(always)]
    fn longest_match_u32(self, tokens: &[u32]) -> Option<(usize, &'a str)> {
        FrozenWordTrie::longest_match_u32(&self, tokens)
    }

    #[inline(always)]
    fn exact_word(self, word: &str) -> Option<&'a str> {
        self.exact(word)
    }
}

/// Reusable per-chunk scratch storing compact 4-byte `u32` token streams.
/// Entries `< ASCII_RUN_TAG` are Unicode scalars; entries with `ASCII_RUN_TAG` or
/// `LATIN_RUN_TAG` index into `runs`.
#[derive(Default)]
pub(crate) struct RomanizeScratch {
    tokens: Vec<u32>,
    runs: Vec<(u32, u32)>,
    pub(crate) english: EnglishScratch,
    han_buf: String,
    han_out: String,
    folded: String,
}

#[derive(Clone, Copy)]
enum SegmentedToken<'a> {
    Ascii(&'a str),
    Char(char),
    Literal(&'a str),
}

#[inline]
fn han(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' |
        '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

#[inline]
fn is_conservative_structural_particle(ch: char) -> bool {
    matches!(
        ch,
        '的' | '了' | '呢' | '吧' | '啊' | '呀' | '嘛' | '哦' | '噢' | '哇' | '呗' | '罢'
    )
}

#[inline]
fn get_char<'a, C: CharAccess<'a>>(
    base: C,
    overlay: Option<&'a CharDictionary>,
    ch: char,
) -> Option<&'a str> {
    overlay
        .and_then(|ov| ov.get(ch))
        .or_else(|| base.get_reading(ch))
}

#[inline(always)]
fn get_cjk_char<'a, C: CharAccess<'a>>(
    base: C,
    overlay: Option<&'a CharDictionary>,
    code: u32,
) -> Option<&'a str> {
    overlay
        .and_then(|ov| ov.get_cjk(code))
        .or_else(|| base.get_cjk_reading(code))
}

#[inline(always)]
fn get_char_u32<'a, C: CharAccess<'a>>(
    base: C,
    overlay: Option<&'a CharDictionary>,
    code: u32,
) -> Option<&'a str> {
    if (CJK_START..=CJK_END).contains(&code) {
        return get_cjk_char(base, overlay, code);
    }
    let ch = char::from_u32(code)?;
    get_char(base, overlay, ch)
}

#[inline]
fn contains_char<'a, C: CharAccess<'a>>(
    base: C,
    overlay: Option<&CharDictionary>,
    ch: char,
) -> bool {
    overlay.is_some_and(|ov| ov.contains_char(ch)) || base.has_char(ch)
}

#[inline]
fn push_nonempty_token(out: &mut String, token: &str) {
    if token.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(token);
}

#[inline]
fn push_ascii_lower_token(out: &mut String, token: &str) {
    if token.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(' ');
    }
    if token.bytes().all(|byte| !byte.is_ascii_uppercase()) {
        out.push_str(token);
    } else {
        for byte in token.bytes() {
            out.push(byte.to_ascii_lowercase() as char);
        }
    }
}

#[inline]
fn push_initial_char(out: &mut String, ch: char) {
    if !out.is_empty() {
        out.push(' ');
    }
    out.push(ch.to_ascii_lowercase());
}

#[inline]
fn push_reading_initials(out: &mut String, reading: &str) {
    let bytes = reading.as_bytes();
    let mut i = 0;
    let mut in_word = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if b == b' ' || (0x09..=0x0D).contains(&b) {
                in_word = false;
            } else if !in_word {
                in_word = true;
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(b.to_ascii_lowercase() as char);
            }
            i += 1;
        } else {
            for ch in reading[i..].chars() {
                if ch.is_whitespace() {
                    in_word = false;
                } else if !in_word {
                    in_word = true;
                    push_initial_char(out, ch);
                }
            }
            return;
        }
    }
}

#[inline(always)]
fn push_run(tokens: &mut Vec<u32>, runs: &mut Vec<(u32, u32)>, tag: u32, begin: u32, end: u32) {
    let idx = u32::try_from(runs.len()).expect("token run count overflow");
    assert!(idx <= RUN_INDEX_MASK, "token run count exceeded tag mask");
    runs.push((begin, end));
    tokens.push(tag | idx);
}

#[derive(Clone, Copy)]
pub(crate) struct Dicts<'d, C, W> {
    pub(crate) base_chars: C,
    pub(crate) overlay_chars: Option<&'d CharDictionary>,
    pub(crate) base_words: W,
    pub(crate) overlay_words: Option<&'d WordTrie>,
}

#[inline]
fn best_word_match<'d, T, W, F>(
    items: &[T],
    base_words: W,
    overlay_words: Option<&'d WordTrie>,
    mut extract: F,
) -> Option<(usize, &'d str)>
where
    W: WordAccess<'d>,
    F: FnMut(&T) -> Option<char> + Copy,
{
    let mut best = base_words.longest_match_items(items, extract);
    if let Some(ov) = overlay_words
        && let Some(ov_match) = ov.longest_match_slice(items, &mut extract)
        && best.is_none_or(|(base_len, _)| ov_match.0 >= base_len)
    {
        best = Some(ov_match);
    }
    best
}

#[inline]
fn best_word_match_u32<'d, W: WordAccess<'d>>(
    tokens: &[u32],
    base_words: W,
    overlay_words: Option<&'d WordTrie>,
) -> Option<(usize, &'d str)> {
    let mut best = base_words.longest_match_u32(tokens);
    if let Some(ov) = overlay_words
        && let Some(ov_match) = ov.longest_match_u32(tokens)
        && best.is_none_or(|(base_len, _)| ov_match.0 >= base_len)
    {
        best = Some(ov_match);
    }
    best
}

#[inline(always)]
fn is_ascii_ws_byte(b: u8) -> bool {
    b == b' ' || (0x09..=0x0D).contains(&b)
}

fn tokenize_spans_into<'d, C: CharAccess<'d>>(
    value: &str,
    base_chars: C,
    overlay_chars: Option<&CharDictionary>,
    tokens: &mut Vec<u32>,
    runs: &mut Vec<(u32, u32)>,
) {
    assert!(
        u32::try_from(value.len()).is_ok(),
        "input length exceeded u32::MAX"
    );
    let bytes = value.as_bytes();
    let len = bytes.len();
    let check_ascii_dict =
        overlay_chars.is_some_and(CharDictionary::has_ascii) || base_chars.has_ascii();
    let skip_ws_check =
        !base_chars.has_whitespace() && !overlay_chars.is_some_and(CharDictionary::has_whitespace);
    let mut run: Option<u32> = None;
    let mut pos = 0usize;
    while pos < len {
        let b0 = bytes[pos];
        if (0xE5..=0xE9).contains(&b0) || (b0 == 0xE4 && bytes[pos + 1] >= 0xB8) {
            if let Some(begin) = run.take() {
                push_run(tokens, runs, ASCII_RUN_TAG, begin, pos as u32);
            }
            let code = ((u32::from(b0 & 0x0F)) << 12)
                | ((u32::from(bytes[pos + 1] & 0x3F)) << 6)
                | u32::from(bytes[pos + 2] & 0x3F);
            tokens.push(code);
            pos += 3;
            continue;
        }
        if b0 < 0x80 {
            if b0.is_ascii_alphanumeric() {
                run.get_or_insert(pos as u32);
                pos += 1;
                continue;
            }
            if let Some(begin) = run.take() {
                push_run(tokens, runs, ASCII_RUN_TAG, begin, pos as u32);
            }
            if check_ascii_dict
                && !is_ascii_ws_byte(b0)
                && contains_char(base_chars, overlay_chars, b0 as char)
            {
                tokens.push(u32::from(b0));
            }
            pos += 1;
            continue;
        }
        if let Some(begin) = run.take() {
            push_run(tokens, runs, ASCII_RUN_TAG, begin, pos as u32);
        }
        let ch = value[pos..].chars().next().expect("valid UTF-8");
        if han(ch)
            || ((skip_ws_check || !ch.is_whitespace())
                && contains_char(base_chars, overlay_chars, ch))
        {
            tokens.push(ch as u32);
        }
        pos += ch.len_utf8();
    }
    if let Some(begin) = run {
        push_run(tokens, runs, ASCII_RUN_TAG, begin, len as u32);
    }
}

fn tokenize_english_spans_into<'d, C: CharAccess<'d>>(
    value: &str,
    base_chars: C,
    overlay_chars: Option<&CharDictionary>,
    tokens: &mut Vec<u32>,
    runs: &mut Vec<(u32, u32)>,
) {
    assert!(
        u32::try_from(value.len()).is_ok(),
        "input length exceeded u32::MAX"
    );
    let bytes = value.as_bytes();
    let len = bytes.len();
    let check_ascii_dict =
        overlay_chars.is_some_and(CharDictionary::has_ascii) || base_chars.has_ascii();
    let skip_ws_check =
        !base_chars.has_whitespace() && !overlay_chars.is_some_and(CharDictionary::has_whitespace);
    let mut pos = 0usize;
    while pos < len {
        let b0 = bytes[pos];
        if (0xE5..=0xE9).contains(&b0) || (b0 == 0xE4 && bytes[pos + 1] >= 0xB8) {
            let code = ((u32::from(b0 & 0x0F)) << 12)
                | ((u32::from(bytes[pos + 1] & 0x3F)) << 6)
                | u32::from(bytes[pos + 2] & 0x3F);
            tokens.push(code);
            pos += 3;
            continue;
        }
        let start = pos;
        if b0 < 0x80 {
            pos += 1;
            if !b0.is_ascii_alphanumeric() {
                if check_ascii_dict
                    && !is_ascii_ws_byte(b0)
                    && contains_char(base_chars, overlay_chars, b0 as char)
                {
                    tokens.push(u32::from(b0));
                }
                continue;
            }
        } else {
            let ch = value[pos..].chars().next().expect("valid UTF-8");
            pos += ch.len_utf8();
            if !english::is_latin_or_alnum_char(ch) {
                if han(ch)
                    || ((skip_ws_check || !ch.is_whitespace())
                        && contains_char(base_chars, overlay_chars, ch))
                {
                    tokens.push(ch as u32);
                }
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
                            value[after_idx..]
                                .chars()
                                .next()
                                .is_some_and(english::is_latin_or_alnum_char)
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
            let next_ch = value[pos..].chars().next().expect("valid UTF-8");
            let next_len = next_ch.len_utf8();
            if english::is_latin_or_alnum_char(next_ch) || english::is_combining_diacritic(next_ch)
            {
                pos += next_len;
                end = pos;
            } else if english::is_apostrophe(next_ch) {
                let after_idx = pos + next_len;
                pos = after_idx;
                if after_idx < len
                    && value[after_idx..]
                        .chars()
                        .next()
                        .is_some_and(english::is_latin_or_alnum_char)
                {
                    end = after_idx;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        push_run(tokens, runs, LATIN_RUN_TAG, start as u32, end as u32);
    }
}

fn emit_unfiltered_spans<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    tokens: &[u32],
    runs: &[(u32, u32)],
    dicts: Dicts<'d, C, W>,
    out: &mut String,
) {
    let mut start = 0;
    while start < tokens.len() {
        let tok = tokens[start];
        if tok < ASCII_RUN_TAG {
            if let Some((length, reading)) =
                best_word_match_u32(&tokens[start..], dicts.base_words, dicts.overlay_words)
            {
                push_nonempty_token(out, reading);
                start += length;
            } else {
                if let Some(reading) = get_char_u32(dicts.base_chars, dicts.overlay_chars, tok) {
                    push_nonempty_token(out, reading);
                }
                start += 1;
            }
        } else {
            let (begin, end) = runs[(tok & RUN_INDEX_MASK) as usize];
            let token = &value[begin as usize..end as usize];
            if let Some(reading) = dicts
                .overlay_words
                .and_then(|words| words.exact_ascii_lowercase(token))
            {
                push_nonempty_token(out, reading);
            } else {
                push_ascii_lower_token(out, token);
            }
            start += 1;
        }
    }
}

pub(crate) fn romanize_str_into<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    scratch: &mut RomanizeScratch,
    out: &mut String,
) {
    out.clear();
    scratch.tokens.clear();
    scratch.runs.clear();
    tokenize_spans_into(
        value,
        dicts.base_chars,
        dicts.overlay_chars,
        &mut scratch.tokens,
        &mut scratch.runs,
    );
    emit_unfiltered_spans(value, &scratch.tokens, &scratch.runs, dicts, out);
}

pub(crate) fn romanize_english_into<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    stem: bool,
    scratch: &mut RomanizeScratch,
    out: &mut String,
) {
    out.clear();
    scratch.tokens.clear();
    scratch.runs.clear();
    tokenize_english_spans_into(
        value,
        dicts.base_chars,
        dicts.overlay_chars,
        &mut scratch.tokens,
        &mut scratch.runs,
    );
    let mut start = 0;
    while start < scratch.tokens.len() {
        let tok = scratch.tokens[start];
        if tok < ASCII_RUN_TAG {
            if let Some((length, reading)) = best_word_match_u32(
                &scratch.tokens[start..],
                dicts.base_words,
                dicts.overlay_words,
            ) {
                push_nonempty_token(out, reading);
                start += length;
            } else {
                if let Some(reading) = get_char_u32(dicts.base_chars, dicts.overlay_chars, tok) {
                    push_nonempty_token(out, reading);
                }
                start += 1;
            }
        } else {
            let (begin, end) = scratch.runs[(tok & RUN_INDEX_MASK) as usize];
            let token = &value[begin as usize..end as usize];
            let normalized =
                english::normalize_english_token_scratch(token, stem, &mut scratch.english);
            if let Some(reading) = dicts
                .overlay_words
                .and_then(|words| words.exact(normalized))
            {
                push_nonempty_token(out, reading);
            } else {
                push_nonempty_token(out, normalized);
            }
            start += 1;
        }
    }
}

fn romanize_initials_with_scratch<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    tokens: &mut Vec<u32>,
    runs: &mut Vec<(u32, u32)>,
    out: &mut String,
) {
    out.clear();
    tokens.clear();
    runs.clear();
    tokenize_spans_into(value, dicts.base_chars, dicts.overlay_chars, tokens, runs);
    let mut start = 0;
    while start < tokens.len() {
        let tok = tokens[start];
        if tok < ASCII_RUN_TAG {
            if let Some((length, reading)) =
                best_word_match_u32(&tokens[start..], dicts.base_words, dicts.overlay_words)
            {
                push_reading_initials(out, reading);
                start += length;
            } else {
                if let Some(reading) = get_char_u32(dicts.base_chars, dicts.overlay_chars, tok) {
                    push_reading_initials(out, reading);
                }
                start += 1;
            }
        } else {
            let (begin, end) = runs[(tok & RUN_INDEX_MASK) as usize];
            let token = &value[begin as usize..end as usize];
            if let Some(reading) = dicts
                .overlay_words
                .and_then(|words| words.exact_ascii_lowercase(token))
            {
                push_reading_initials(out, reading);
            } else if let Some(first) = token.chars().next() {
                push_initial_char(out, first);
            }
            start += 1;
        }
    }
}

pub(crate) fn romanize_initials_into<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    scratch: &mut RomanizeScratch,
    out: &mut String,
) {
    romanize_initials_with_scratch(value, dicts, &mut scratch.tokens, &mut scratch.runs, out);
}

/// Parse an initials query (ASCII/fullwidth initials or Han text) into positional
/// single-character tokens matching pg_pinyin v0.0.11.
pub(crate) fn initials_query_tokens_append<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    scratch: &mut RomanizeScratch,
    out: &mut Vec<String>,
) {
    if value.is_ascii() {
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                out.push((byte.to_ascii_lowercase() as char).to_string());
            }
        }
        return;
    }

    scratch.han_buf.clear();
    let flush_han = |scratch: &mut RomanizeScratch, out: &mut Vec<String>| {
        if scratch.han_buf.is_empty() {
            return;
        }
        romanize_initials_with_scratch(
            &scratch.han_buf,
            dicts,
            &mut scratch.tokens,
            &mut scratch.runs,
            &mut scratch.han_out,
        );
        for part in scratch.han_out.split_whitespace() {
            out.push(part.to_string());
        }
        scratch.han_buf.clear();
    };

    for ch in value.chars() {
        if han(ch) || (!ch.is_ascii() && contains_char(dicts.base_chars, dicts.overlay_chars, ch)) {
            scratch.han_buf.push(ch);
            continue;
        }
        flush_han(scratch, out);
        if ch.is_whitespace() || english::is_apostrophe(ch) {
            continue;
        }
        scratch.folded.clear();
        if english::fold_latin_char(ch, &mut scratch.folded) {
            for fc in scratch.folded.chars() {
                if fc.is_ascii_alphanumeric() {
                    out.push(fc.to_string());
                }
            }
        }
    }
    flush_han(scratch, out);
}

/// Conservative entity/POS-protected filtered romanization (opt-in):
/// - Protects short texts (`<= 4` tokens) completely.
/// - Protects all matched multi-character phrases (`len >= 2`), entities, names,
///   negation, scope/direction words, and token position 0.
/// - Drops only standalone singleton structural/modal particles.
pub(crate) fn romanize_filtered_into<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    value: &str,
    dicts: Dicts<'d, C, W>,
    scratch: &mut RomanizeScratch,
    out: &mut String,
) {
    out.clear();
    scratch.tokens.clear();
    scratch.runs.clear();
    tokenize_spans_into(
        value,
        dicts.base_chars,
        dicts.overlay_chars,
        &mut scratch.tokens,
        &mut scratch.runs,
    );
    if scratch.tokens.len() <= FILTERED_SHORT_TOKEN_LIMIT {
        emit_unfiltered_spans(value, &scratch.tokens, &scratch.runs, dicts, out);
        return;
    }

    let mut start = 0;
    while start < scratch.tokens.len() {
        let tok = scratch.tokens[start];
        if tok < ASCII_RUN_TAG {
            let ch = char::from_u32(tok);
            if let Some((length, reading)) = best_word_match_u32(
                &scratch.tokens[start..],
                dicts.base_words,
                dicts.overlay_words,
            ) {
                if length >= 2
                    || start == 0
                    || ch.is_none_or(|c| !is_conservative_structural_particle(c))
                {
                    push_nonempty_token(out, reading);
                }
                start += length;
            } else {
                if (start == 0 || ch.is_none_or(|c| !is_conservative_structural_particle(c)))
                    && let Some(reading) = get_char_u32(dicts.base_chars, dicts.overlay_chars, tok)
                {
                    push_nonempty_token(out, reading);
                }
                start += 1;
            }
        } else {
            let (begin, end) = scratch.runs[(tok & RUN_INDEX_MASK) as usize];
            let token = &value[begin as usize..end as usize];
            if let Some(reading) = dicts
                .overlay_words
                .and_then(|words| words.exact_ascii_lowercase(token))
            {
                push_nonempty_token(out, reading);
            } else {
                push_ascii_lower_token(out, token);
            }
            start += 1;
        }
    }

    if out.is_empty() && !scratch.tokens.is_empty() {
        emit_unfiltered_spans(value, &scratch.tokens, &scratch.runs, dicts, out);
    }
}

#[inline]
pub(crate) fn romanize_chars_into<'d, C: CharAccess<'d>>(
    value: &str,
    base_chars: C,
    overlay_chars: Option<&'d CharDictionary>,
    out: &mut String,
) {
    out.clear();
    let bytes = value.as_bytes();
    let len = bytes.len();
    let check_ascii_dict =
        overlay_chars.is_some_and(CharDictionary::has_ascii) || base_chars.has_ascii();
    let skip_ws_check =
        !base_chars.has_whitespace() && !overlay_chars.is_some_and(CharDictionary::has_whitespace);
    let mut run: Option<usize> = None;
    let mut pos = 0usize;
    while pos < len {
        let b0 = bytes[pos];
        if (0xE5..=0xE9).contains(&b0) || (b0 == 0xE4 && bytes[pos + 1] >= 0xB8) {
            if let Some(begin) = run.take() {
                push_ascii_lower_token(out, &value[begin..pos]);
            }
            let code = ((u32::from(b0 & 0x0F)) << 12)
                | ((u32::from(bytes[pos + 1] & 0x3F)) << 6)
                | u32::from(bytes[pos + 2] & 0x3F);
            if let Some(reading) = get_cjk_char(base_chars, overlay_chars, code) {
                push_nonempty_token(out, reading);
            }
            pos += 3;
            continue;
        }
        if b0 < 0x80 {
            if b0.is_ascii_alphanumeric() {
                run.get_or_insert(pos);
                pos += 1;
                continue;
            }
            if let Some(begin) = run.take() {
                push_ascii_lower_token(out, &value[begin..pos]);
            }
            if check_ascii_dict
                && !is_ascii_ws_byte(b0)
                && let Some(reading) = get_char(base_chars, overlay_chars, b0 as char)
            {
                push_nonempty_token(out, reading);
            }
            pos += 1;
            continue;
        }
        if let Some(begin) = run.take() {
            push_ascii_lower_token(out, &value[begin..pos]);
        }
        let ch = value[pos..].chars().next().expect("valid UTF-8");
        if (skip_ws_check || han(ch) || !ch.is_whitespace())
            && let Some(reading) = get_char(base_chars, overlay_chars, ch)
        {
            push_nonempty_token(out, reading);
        }
        pos += ch.len_utf8();
    }
    if let Some(begin) = run {
        push_ascii_lower_token(out, &value[begin..]);
    }
}

fn tokenize_segmented_into<'a, 'd, C: CharAccess<'d>>(
    value: &'a str,
    base_chars: C,
    overlay_chars: Option<&CharDictionary>,
    out: &mut Vec<SegmentedToken<'a>>,
) {
    let mut run = None;
    for (start, ch) in value.char_indices() {
        if ch.is_ascii_alphanumeric() {
            run.get_or_insert(start);
            continue;
        }
        if let Some(begin) = run.take() {
            out.push(SegmentedToken::Ascii(&value[begin..start]));
        }
        if ch.is_whitespace() {
            continue;
        }
        if han(ch) || contains_char(base_chars, overlay_chars, ch) {
            out.push(SegmentedToken::Char(ch));
        }
    }
    if let Some(begin) = run {
        out.push(SegmentedToken::Ascii(&value[begin..]));
    }
}

#[inline]
fn segmented_char(token: &SegmentedToken<'_>) -> Option<char> {
    match *token {
        SegmentedToken::Char(ch) => Some(ch),
        SegmentedToken::Ascii(_) | SegmentedToken::Literal(_) => None,
    }
}

fn emit_segmented_tokens<'d, C: CharAccess<'d>, W: WordAccess<'d>>(
    tokens: &[SegmentedToken<'_>],
    base_chars: C,
    overlay_chars: Option<&'d CharDictionary>,
    base_words: W,
    overlay_words: Option<&'d WordTrie>,
    out: &mut String,
) {
    let mut start = 0;
    while start < tokens.len() {
        match tokens[start] {
            SegmentedToken::Ascii(token) => {
                if let Some(reading) =
                    overlay_words.and_then(|words| words.exact_ascii_lowercase(token))
                {
                    push_nonempty_token(out, reading);
                } else {
                    push_ascii_lower_token(out, token);
                }
                start += 1;
            }
            SegmentedToken::Literal(token) => {
                push_nonempty_token(out, token);
                start += 1;
            }
            SegmentedToken::Char(ch) => {
                if let Some((length, reading)) =
                    best_word_match(&tokens[start..], base_words, overlay_words, segmented_char)
                {
                    push_nonempty_token(out, reading);
                    start += length;
                } else {
                    if let Some(reading) = get_char(base_chars, overlay_chars, ch) {
                        push_nonempty_token(out, reading);
                    }
                    start += 1;
                }
            }
        }
    }
}

/// A pre-segmented dictionary word is atomic. Mixed tokenizer chunks still
/// need normalization, while opaque labels such as "unknown-token" retain
/// the spelling supplied by the caller.
pub(crate) fn romanize_segmented_into<'d, S, C, W>(
    chunks: &[S],
    chars: C,
    words: W,
    out: &mut String,
) where
    S: AsRef<str>,
    C: CharAccess<'d>,
    W: WordAccess<'d>,
{
    out.clear();
    let mut tokens = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let text = chunk.as_ref().trim();
        if text.is_empty() {
            continue;
        }
        if text.bytes().all(|ch| ch.is_ascii_alphanumeric()) {
            tokens.push(SegmentedToken::Ascii(text));
        } else if text.chars().nth(1).is_some()
            && let Some(reading) = words.exact_word(text)
        {
            tokens.push(SegmentedToken::Literal(reading));
        } else if text.chars().any(|ch| han(ch) || chars.has_char(ch)) {
            tokenize_segmented_into(text, chars, None, &mut tokens);
        } else if text.chars().any(char::is_alphanumeric) {
            tokens.push(SegmentedToken::Literal(text));
        }
    }
    emit_segmented_tokens(&tokens, chars, None, words, None, out);
}

#[cfg(test)]
fn romanize<'a>(
    inputs: impl IntoIterator<Item = &'a str>,
    base_chars: &CharDictionary,
    overlay_chars: Option<&CharDictionary>,
    base_words: &WordTrie,
    overlay_words: Option<&WordTrie>,
) -> String {
    let mut tokens = Vec::new();
    for input in inputs {
        tokenize_segmented_into(input, base_chars, overlay_chars, &mut tokens);
    }
    let mut out = String::with_capacity(tokens.len().saturating_mul(5));
    emit_segmented_tokens(
        &tokens,
        base_chars,
        overlay_chars,
        base_words,
        overlay_words,
        &mut out,
    );
    out
}

#[cfg(test)]
fn romanize_chars(
    value: &str,
    base_chars: &CharDictionary,
    overlay_chars: Option<&CharDictionary>,
) -> String {
    let mut out = String::with_capacity(value.len());
    romanize_chars_into(value, base_chars, overlay_chars, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_precede_singletons_and_keep_unmapped_han() {
        let chars = CharDictionary::from_pairs([("葛", "|ge|"), ("优", "|you|")]);
        let words = WordTrie::from_pairs([
            ("葛", "singleton"),
            ("葛优", "surname you"),
            ("𰻞优", "bian you"),
        ]);
        assert_eq!(
            romanize(["葛优ABC！"], &chars, None, &words, None),
            "surname you abc"
        );
        assert_eq!(
            romanize(["葛", "优ABC", "！"], &chars, None, &words, None),
            "surname you abc"
        );
        assert_eq!(romanize(["𰻞优"], &chars, None, &words, None), "bian you");
        assert_eq!(romanize(["𰻞!"], &chars, None, &words, None), "");
        assert_eq!(
            romanize(["ABC", "DEF"], &chars, None, &words, None),
            "abc def"
        );
        assert_eq!(romanize_chars("葛优ABC！", &chars, None), "ge you abc");
    }

    #[test]
    fn delta_overlay_matches_merged_longest_match_and_empty_override_semantics() {
        let base_chars =
            CharDictionary::from_pairs([("葛", "|ge|"), ("优", "|you|"), ("甲", "|jia|")]);
        let overlay_chars = CharDictionary::from_pairs([("葛", "|||"), ("优", "|YOU2|")]);
        let base_words = WordTrie::from_pairs([
            ("葛优", "base two"),
            ("葛优甲", "base three"),
            ("甲乙", "base jia yi"),
        ]);
        let overlay_words = WordTrie::from_pairs([("葛优", "overlay two"), ("甲乙", "   ")]);

        // Longer base phrase still wins over shorter overlay phrase.
        assert_eq!(
            romanize(
                ["葛优甲"],
                &base_chars,
                Some(&overlay_chars),
                &base_words,
                Some(&overlay_words)
            ),
            "base three"
        );
        // Equal-length overlay phrase overrides base phrase.
        assert_eq!(
            romanize(
                ["葛优"],
                &base_chars,
                Some(&overlay_chars),
                &base_words,
                Some(&overlay_words)
            ),
            "overlay two"
        );
        // Empty overlay word overrides base word without falling back to characters.
        assert_eq!(
            romanize(
                ["甲乙"],
                &base_chars,
                Some(&overlay_chars),
                &base_words,
                Some(&overlay_words)
            ),
            ""
        );
        // Empty overlay char overrides base char reading.
        assert_eq!(
            romanize_chars("葛优甲", &base_chars, Some(&overlay_chars)),
            "you2 jia"
        );
    }

    #[test]
    fn word_trie_handles_embedded_dictionary_and_duplicate_last_write_wins() {
        let mut chars_builder = CharDictionaryBuilder::with_capacity(512);
        for line in include_str!("../data/pinyin_mapping.csv").lines() {
            if let Some((character, pinyin)) = line.trim_end_matches('\r').split_once(',') {
                chars_builder.insert(character, pinyin);
            }
        }
        let chars = chars_builder.build();

        let mut words_builder = WordTrieBuilder::with_capacity(512);
        for line in include_str!("../data/pinyin_words.csv").lines().take(2000) {
            if let Some((word, pinyin)) = line.trim_end_matches('\r').split_once(',') {
                words_builder.insert(word, pinyin);
            }
        }
        words_builder.insert("葛优", "first");
        words_builder.insert("葛优", "second");
        let words = words_builder.build();

        assert_eq!(romanize(["葛优"], &chars, None, &words, None), "second");
        assert_eq!(romanize_chars("中国ABC", &chars, None), "zhong guo abc");
    }
}
