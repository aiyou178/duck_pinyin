-- Run after LOAD './build/release/duck_pinyin.duckdb_extension'.
-- This example owns the table pinyin_documents and macro pinyin_search.
INSTALL fts;
LOAD fts;

CREATE TABLE pinyin_documents (
    id BIGINT PRIMARY KEY,
    content VARCHAR NOT NULL,
    pinyin VARCHAR NOT NULL
);
INSERT INTO pinyin_documents
SELECT id, content, pinyin_word_romanize(content)
FROM (VALUES
    (1, '重庆银行'),
    (2, '重阳银行'),
    (3, '重庆音乐'),
    (4, '西安'),
    (5, '先安'),
    (6, '武汉黄鹤楼'),
    (7, '银行重庆'),
    (8, '重庆商业银行')
) AS documents(id, content);

PRAGMA create_fts_index(
    'pinyin_documents', 'id', 'pinyin',
    stemmer = 'none', stopwords = 'none', ignore = '[^a-z0-9]+',
    strip_accents = false, lower = true
);

-- Expand each syllable pattern against the indexed vocabulary, then use OR
-- candidate retrieval. Applying AND to alternative expansions would lose hits.
-- Do not truncate the vocabulary expansion: that would silently lose recall.
-- The residual matcher enforces token order, repeated terms, and total gaps.
CREATE MACRO pinyin_search(user_query, query_mode := 'compat', phrase_slope := 0) AS TABLE
WITH query_patterns AS (
    SELECT unnest(pinyin_regex_phrase_patterns_mode(user_query, query_mode)) AS pattern
), expanded_terms AS (
    SELECT DISTINCT vocabulary.term
    FROM fts_main_pinyin_documents.dict AS vocabulary
    WHERE EXISTS (
        SELECT 1 FROM query_patterns
        WHERE regexp_full_match(vocabulary.term, query_patterns.pattern)
    )
), expanded_query AS (
    SELECT string_agg(term, ' ' ORDER BY term) AS terms FROM expanded_terms
), candidates AS (
    SELECT documents.*,
           fts_main_pinyin_documents.match_bm25(documents.id, expanded_query.terms) AS score
    FROM pinyin_documents AS documents CROSS JOIN expanded_query
)
SELECT id, content, pinyin, score
FROM candidates
WHERE score IS NOT NULL
  AND pinyin_matches(pinyin, user_query, query_mode, phrase_slope);

