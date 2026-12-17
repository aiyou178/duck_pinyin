-- Run after loading the locally built native extension.
SELECT pinyin_char_romanize('我ABC们123');
SELECT pinyin_word_romanize('重庆银行');
SELECT pinyin_word_romanize_batch(['重庆', NULL, '音乐']);
SELECT pinyin_word_romanize_tokens(['重庆', '银行', 'ABC']);
SELECT pinyin_word_romanize(
    '重庆银行',
    MAP {}::MAP(VARCHAR, VARCHAR),
    MAP {'重庆': 'chong qing', '银行': 'yin hang'}
);
SELECT pinyin_regex_phrase_patterns('whh');
SELECT pinyin_regex_phrase_patterns_mode('xi''an', 'full');
SELECT pinyin_matches(pinyin_word_romanize('武汉黄鹤楼'), 'whh');
SELECT pinyin_matches(pinyin_word_romanize('重庆商业银行'), 'chongqingyinhang', 'full', 2);
SELECT regexp_matches(pinyin_word_romanize('西安'), pinyin_phrase('xi''an'));
SELECT pinyin_english_stem('Running');
SELECT pinyin_english_normalize('PostgreSQL’s Café naïve résumé ＡＢＣ123 running!');
SELECT pinyin_word_romanize_english('上海 Café 的 running databases 指南');
SELECT pinyin_word_romanize_english_batch(['PostgreSQL''s running', NULL, '重庆 Café']);
SELECT pinyin_initials('中国银行北京分行');
SELECT pinyin_initials_batch(['单田芳', NULL, '东莞市莞城']);
SELECT pinyin_initials_query_tokens('ZGYH');
SELECT regexp_matches(pinyin_initials('中国银行北京分行'), pinyin_initials_phrase('zgyh'));
SELECT pinyin_word_romanize_filtered('中国银行的信用卡业务');
SELECT pinyin_word_romanize_filtered_batch(['好的', NULL, '中国银行的信用卡业务']);
