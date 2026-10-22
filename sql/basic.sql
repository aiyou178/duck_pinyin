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
