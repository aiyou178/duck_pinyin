# duck_pinyin

[English](README.md) · **简体中文**

在 DuckDB 中把汉字转为普通话拼音，按全拼或首字母搜索。「重庆银行」会按词读作 `chong qing yin hang`，输入 `whh` 可以找到「武汉黄鹤楼」。

## 安装

在所用 DuckDB 版本和平台上安装一次社区签名版，在需要使用拼音函数的会话中加载。

```sql
INSTALL duck_pinyin FROM community;
LOAD duck_pinyin;

SELECT extension_version FROM duckdb_extensions() WHERE extension_name = 'duck_pinyin';
```

**0.1.2** 支持 DuckDB **2.0.0 和 2.0.1**，覆盖 Linux、macOS 和 Windows，各提供 x86-64 和 ARM64 原生包。上面的查询会显示当前平台从社区仓库取得的扩展版本。[社区兼容矩阵](https://duckdb.org/community_extensions/extensions/duck_pinyin)

在 macOS 应用中内置 DuckDB 2.0.1 时，可以把 `duck_pinyin` 静态链接进引擎供离线使用。[静态 SDK 构建与接入](docs/macos-static-sdk.md)

要使用指定的 GitHub 发布版本，下载对应平台的原生 ZIP，用配套的 `.sha256` 文件校验后解压。Linux 包在 Ubuntu 24.04 上构建。用 `duckdb -unsigned` 启动命令行，再通过绝对路径加载文件。[0.1.2 下载](https://github.com/aiyou178/duck_pinyin/releases/tag/v0.1.2)

```sql
LOAD '/absolute/path/to/duck_pinyin.duckdb_extension';
```

### DuckDB-Wasm

下载与 DuckDB-Wasm 引擎版本和 bundle 对应的 ZIP，用 `.sha256` 校验后，把解压出的 `repository/` 目录放在应用同源地址下。打开 DuckDB-Wasm 时，将 `extensionRepository` 设为该目录的 URL，开启 `allowUnsignedExtensions: true`，然后执行 `INSTALL duck_pinyin;` 和 `LOAD duck_pinyin;`。`wasm_threads` 需要启用跨源隔离的页面。[Wasm 下载](https://github.com/aiyou178/duck_pinyin/releases/tag/v0.1.2)

DuckDB 2.0.0 和 2.0.1 的浏览器版可使用 `wasm_eh` 单线程扩展或 `wasm_threads` 共享内存扩展。两个模块复用相同的 Rust 算法、词典以及带说明和示例的 SQL 函数。启用 Emscripten 6.0.9 后运行：

```sh
DUCKDB_PLATFORM=wasm_eh make configure_ci
make wasm_eh wasm_threads
```

默认引擎为 2.0.1。构建与测试 2.0.0 时设置环境变量 `DUCKDB_VERSION=2.0.0`。产物保存在 `build/wasm/<版本>/<平台>/`，同时写入 Community CI 使用的 `build/<平台>/extension/duck_pinyin/duck_pinyin.duckdb_extension.wasm`。在 `tests/wasm` 目录执行 `npm ci` 和 `npx playwright-core install chromium`，再运行 `node test.mjs wasm_eh` 或 `node test.mjs wasm_threads` 可验证浏览器加载与查询。多线程引擎需要启用跨源隔离的页面。

## 使用

逐词转换优先匹配最长词组，可以区分「重庆」的「重」和「银行」的「行」等多音字。逐字转换对每个字采用词典的第一个读音。两者均输出小写、无调、以空格分隔的拼音。

```sql
SELECT pinyin_char_romanize('重庆银行');                         -- zhong qing yin xing
SELECT pinyin_word_romanize('重庆银行');                         -- chong qing yin hang
SELECT pinyin_word_romanize_batch(['重庆', NULL, '音乐']);       -- ['chong qing', NULL, 'yin yue']
SELECT pinyin_word_romanize_tokens(['重庆', '银行', 'ABC']);     -- chong qing yin hang abc
SELECT pinyin_char_romanize('单', MAP {'单': 'shan'});           -- shan
SELECT pinyin_word_romanize_english('上海 Café 的 running databases 指南'); -- shang hai cafe de run databas zhi nan
SELECT pinyin_initials('中国银行北京分行');                      -- z g y h b j f h
SELECT pinyin_word_romanize_filtered('中国银行的信用卡业务');    -- zhong guo yin hang xin yong ka ye wu
```

将转换后的拼音列传给 `pinyin_matches`。匹配可以从列里任意音节开始，并保持查询音节的顺序。

```sql
WITH places(name) AS (VALUES ('武汉黄鹤楼'), ('重庆银行'))
SELECT name FROM places
WHERE pinyin_matches(pinyin_word_romanize(name), 'whh', 'initials');
-- 武汉黄鹤楼

SELECT pinyin_matches('chong qing shang ye yin hang', 'chongqingyinhang', 'full', 2);
-- true
```

<details>
<summary>SQL 函数与匹配规则</summary>

- `pinyin_word_romanize_tokens` 接受一篇文档的分词结果。`pinyin_word_romanize_batch` 接受多篇独立文档，保留顺序和 NULL 元素。SQL 参数为 NULL 时返回 NULL。分词列表的元素和词典值必须非 NULL。
- 用 `pinyin_char_romanize(text, chars)` 或 `pinyin_word_romanize(text, chars, words)` 为本次调用指定读音。字典和词典的类型均为 `MAP(VARCHAR, VARCHAR)`。词组长度相同时优先采用自定义读音。读音变更后应重新计算已存储的拼音列。
- `pinyin_english_stem(word)` 和 `pinyin_english_normalize(text [, stem])` 会折叠拉丁变音符、连字、全角字母数字并去除英文所有格，默认启用 Snowball Porter2 词干提取。`pinyin_word_romanize_english(text [, stem [, chars, words]])` 和 `pinyin_word_romanize_english_batch(documents [, stem])` 将中文按词转写与英文规范化结合在一起。
- `pinyin_initials(text [, chars, words])` 和 `pinyin_initials_batch(documents)` 输出按词消歧后以空格分隔的单字符位置首字母。`pinyin_initials_query_tokens(query)` 把 ASCII、全角或汉字查询拆分为有序单字符列表，`pinyin_initials_phrase(query [, slope])` 生成 `slope = 0` 的连续首字母 DuckDB RE2 正则表达式。
- `pinyin_word_romanize_filtered(text [, chars, words])` 和 `pinyin_word_romanize_filtered_batch(documents)` 为可选保守过滤模式，在超过 4 个词项的文本中跳过独立结构助词（如「的」「了」），同时保留短文本、多字词和首位置词项。
- `pinyin_matches(pinyin, query [, mode [, slope [, generated_pinyin]]])` 默认采用 `compat`，按音节前缀匹配。`full` 匹配完整音节，`initials` 匹配首字母，`autocomplete` 只对最后一个音节做前缀匹配，`auto` 处理混合输入。解析完整音节时优先采用最长音节，连写部分遇到无法解析的后缀时再尝试较短音节，例如将 `tuikuanguize` 切分为 `tui kuan gui ze`。空格和撇号显式划分音节，因此 `xi'an` 是两个音节，`xian` 是一个音节。
- `slope` 表示整段匹配最多可跳过的音节总数，默认值为 0。查询上限为 256 个 Unicode 字符、64 个解析后的音节。空查询或非法输入均无匹配结果。未知模式或负 `slope` 会引发 SQL 错误。
- `pinyin_regex_phrase_patterns` 和 `pinyin_regex_phrase_patterns_mode` 返回各音节的模式。`pinyin_regex_phrase`、`pinyin_regex_phrase_mode` 和全拼模式的 `pinyin_phrase` 生成 DuckDB RE2 表达式，用于匹配连续音节。匹配旧式竖线编码的读音字段时，将 `generated_pinyin` 设为 true。[SQL 示例](sql/basic.sql)

</details>

### 在 SQL 中查阅函数

Community 目录版、Wasm 模块和 macOS 静态 SDK 为每个重载注册了英文说明和可执行的 SQL 示例。加载其中一种构建后，下面的查询会列出 `pinyin_matches` 的四种调用方式。原生通用包使用稳定 V1 C API。

```sql
SELECT parameters, description, comment, examples[1] AS example
FROM duckdb_functions()
WHERE function_name = 'pinyin_matches'
ORDER BY len(parameters);
```

### 用 FTS 给搜索结果排序

核心函数可独立使用。要体验 BM25 排名，在源码仓库或解压目录中启动 DuckDB 命令行，打开一个新数据库。加载 `duck_pinyin` 后执行 `.read sql/fts.sql`，即可创建示例表、官方 FTS 索引和 `pinyin_search` 宏。[FTS 示例](sql/fts.sql)

```sql
SELECT id, content FROM pinyin_search('whh') ORDER BY score DESC, id;
-- 6 | 武汉黄鹤楼
```

修改示例文档后需要重建索引。该宏的查询基准最大测到 1,000 篇文档，在这个规模下展开词项产生了 1,140 万行中间结果。[FTS 耗时和执行计划](https://github.com/aiyou178/duck_pinyin/blob/v0.1.1/benchmarks/RESULTS.md)

## 现有方案对比

| 方案 | 适用场景 |
| --- | --- |
| **duck_pinyin** | 在 DuckDB 内转写汉字，为人名等指定读音，在 SQL 中按音节顺序或首字母匹配。 |
| pg_pinyin | 在 PostgreSQL 中转换拼音，可搭配 ParadeDB 的 `pg_search` 检索。它提供了本项目所用的词典和转写算法。[原项目](https://github.com/aiyou178/pg_pinyin) |
| LuaJIT `pinyin.lua` | 在 DuckDB 中通过 Lua UDF 输出带调拼音、连写拼音或首字母。[Lua 库](https://github.com/alitrack/duckdb-luajit-libs/blob/main/README_cn.md) |
| DuckDB `fts` | 对分词后的文本做 BM25 排名。本项目的示例索引拼音列，再校验召回结果的音节顺序。[官方 FTS](https://github.com/duckdb/duckdb-fts) |
| DuckDB `tantivy` | 对中文原文使用 jieba 分词、BM25 检索和持久命名索引。[社区扩展](https://duckdb.org/community_extensions/extensions/tantivy) |

## 性能

在 Apple M4 Pro 上用 DuckDB 2.0.1 和四个线程处理 100 万篇合成文档。两个版本均使用 release 构建和相同输入，表中耗时为预热后五轮的中位数。

| 操作 | 0.1 | 0.1.1 | 加速比 |
| --- | ---: | ---: | ---: |
| 逐字转换 | 811.83 ms | 97.61 ms | 8.32× |
| 逐词转换 | 1,078.37 ms | 187.15 ms | 5.76× |
| 每批 256 篇逐词转换 | 3,682.31 ms | 546.80 ms | 6.73× |
| 对拼音列执行全拼匹配 | 232.73 ms | 215.90 ms | 1.08× |

新进程首次逐词转换耗时 27.26 ms，旧版为 26.28 ms。与固定版本的 pg_pinyin 核对时，240,623 条字词输入的转写结果和 123 个查询样例的期望结果全部一致。[原始计时、一致性结果与复现命令](https://github.com/aiyou178/duck_pinyin/tree/v0.1.1/benchmarks/results/2026-12-02-v0.1.1)

## 构建与贡献

在源码目录中使用项目固定的 Rust 工具链（1.96.0）、Python 3.12+、Make、CMake 和 C++17 编译器。

```sh
make configure
make release
make check test-core test-fts
```

`make release` 会将匹配当前 DuckDB 补丁版本的社区版生成在 `build/release/duck_pinyin.duckdb_extension`。要验证指定版本，请在安装了对应 DuckDB 的 Python 环境运行 `python scripts/build_catalog.py --engine 2.0.1 --test`。该命令会把扩展安装到临时目录，执行全部目录示例并运行 SQL 和 FTS 测试。使用 `make portable` 可构建稳定 V1 通用版。

反馈读音问题时，请附上输入文本、期望输出、DuckDB 版本和扩展版本。[问题反馈](https://github.com/aiyou178/duck_pinyin/issues) · [CI](https://github.com/aiyou178/duck_pinyin/actions/workflows/ci.yml)

## 许可与归属

扩展代码采用 MIT 许可。内置词组词典包含改编的 CC-CEDICT 数据，按 CC BY-SA 4.0 分发。再分发二进制或词典时，请保留代码和数据的许可及归属说明。[MIT 许可](LICENSE) · [移植归属](NOTICE.md) · [词典来源与许可](data/NOTICE.md)
