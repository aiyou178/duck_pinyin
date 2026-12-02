# duck_pinyin

[![Build and test](https://github.com/aiyou178/duck_pinyin/actions/workflows/ci.yml/badge.svg)](https://github.com/aiyou178/duck_pinyin/actions/workflows/ci.yml)

**0.1.1** 支持 DuckDB 2.0.0 和 2.0.1。Linux、macOS 和 Windows 均提供 x86-64 与 ARM64 原生包，下载及 SHA-256 校验见
[GitHub Releases](https://github.com/aiyou178/duck_pinyin/releases)。

将 [pg_pinyin](https://github.com/aiyou178/pg_pinyin) 的词典、逐字/逐词转换和拼音查询解析移植为 DuckDB 原生可加载扩展。核心不依赖 PostgreSQL、Python UDF、外部服务或 `fts`；检索示例使用官方 `fts` 扩展提供 BM25。

## 已有扩展与搜索基础

2026-10-22 检查 [DuckDB 扩展介绍](https://duckdb.org/docs/stable/core_extensions/overview)、[社区目录](https://duckdb.org/community_extensions/list_of_extensions)和相关源码，未发现与 `pg_pinyin` 的转换及查询 API 同等的已登记专用拼音扩展。生态已有部分功能：[`luajit` 的 pinyin.lua](https://github.com/alitrack/duckdb-luajit-libs/blob/main/README_cn.md) 支持词组转换、带调/无调和首字母，但没有提供本项目迁移的查询接口。

| 搜索基础 | 适用范围 | 本项目选择 |
| --- | --- | --- |
| [官方 `fts`](https://github.com/duckdb/duckdb-fts) | 持久全文索引、BM25；可配置停用词、词干 | 主选；候选召回和排名，拼音匹配负责顺序及前缀语义 |
| [社区 `tantivy`](https://duckdb.org/community_extensions/extensions/tantivy) | 每次调用构建内存索引，最多 100 万行；临时表及未提交事务不可见 | 不是本项目的主索引层 |
| [社区 `marisa`](https://duckdb.org/community_extensions/extensions/marisa) | 静态 trie、前缀建议 | 可用于补全词表 |
| [社区 `rapidfuzz`](https://duckdb.org/community_extensions/extensions/rapidfuzz) | 距离与相似度 | 可用于候选重排 |

`fuzzycomplete` 服务于 CLI 的 SQL 名称补全，不用于业务拼音检索。`fts` 的分词器也不提供 `pdb.icu` 或 jieba 的直接等价物：本项目用原词典的最长词组匹配处理多音字，也允许传入外部分词后的 token 列表。

## 构建与加载

需要 Rust、Python 3.12+ 和 Make。构建使用 **DuckDB 2.0.1** 和 Rust `duckdb` crate **1.20000.0**。使用官方 Rust 模板的 C extension API 方案，无须编译 DuckDB 引擎。扩展采用 DuckDB 2.0 继续支持的稳定 V1 C API，入口与元数据均固定 `v1.5.6`，没有依赖 2.0 的新 V2 API。每个平台的同一份扩展二进制均在 DuckDB 2.0.0 和 2.0.1 上运行 SQL 与 FTS 测试。

```sh
make configure
make release
make test-core
make test-fts
```

生成 `build/release/duck_pinyin.duckdb_extension` 及版本记录 `duck_pinyin.json`。本地构建没有 DuckDB 官方签名，使用允许加载未签名扩展的连接：

```python
import duckdb

con = duckdb.connect(config={"allow_unsigned_extensions": "true"})
con.execute("LOAD 'build/release/duck_pinyin.duckdb_extension'")
print(con.execute("SELECT pinyin_word_romanize('重庆银行')").fetchone())
# ('chong qing yin hang',)
```

以上 Python 请使用 `.venv/bin/python`（Windows 为 `.venv/Scripts/python.exe`）。DuckDB 2.0.0 和 2.0.1 CLI 可用 `duckdb -unsigned` 加载匹配本机架构的文件。社区版通过 `INSTALL duck_pinyin FROM community; LOAD duck_pinyin;` 安装，可用版本与平台见 [DuckDB 社区目录](https://duckdb.org/community_extensions/extensions/duck_pinyin)。

GitHub 发布包包含原生扩展、版本/源提交记录、完整数据许可与运行时词典。下载与本机
平台匹配的 zip，解压后在开启 `allow_unsigned_extensions` 的连接中加载其中的
`duck_pinyin.duckdb_extension`。Linux 包名包含已验证的 Ubuntu runner；该包不承诺兼容
更旧的 glibc。社区仓库使用 DuckDB 的构建环境单独生成、签名和分发。

## 转换接口

| SQL | 返回值与含义 |
| --- | --- |
| `pinyin_char_romanize(text)` | `VARCHAR`；逐字使用首个读音 |
| `pinyin_word_romanize(text)` | `VARCHAR`；最长词组消歧，未命中时回退逐字 |
| `pinyin_word_romanize_tokens(tokens)` | `VARCHAR`；`VARCHAR[]` 表示同一文档已经分词的 token |
| `pinyin_word_romanize_batch(documents)` | `VARCHAR[]`；每项是独立文档，保留 NULL 元素 |
| `pinyin_char_romanize(text, char_overrides)` | 显式 `MAP(VARCHAR,VARCHAR)` 字符读音覆盖 |
| `pinyin_word_romanize(text, char_overrides, word_overrides)` | 显式字符/词组 MAP 覆盖 |

```sql
SELECT pinyin_char_romanize('我ABC们123');       -- wo abc men 123
SELECT pinyin_word_romanize('重庆银行');          -- chong qing yin hang
SELECT pinyin_word_romanize_batch(['重庆', NULL, '音乐']);
-- [chong qing, NULL, yin yue]
SELECT pinyin_word_romanize_tokens(['重庆', '银行', 'ABC']);
-- chong qing yin hang abc
SELECT pinyin_word_romanize(
    '重庆银行', MAP {}::MAP(VARCHAR,VARCHAR), MAP {'银行': 'yin hang'}
);
```

输出为小写、无调、空格分隔的音节，ASCII 字母/数字连续片段保留，未知字符和标点作为分隔处理。逐词转换优先选最长词组，即使某个汉字只有词组读音。相同长度的自定义词组优先于内置词组。多字词条和外部分词提供的标签（如 `unknown-token`）保留边界；混合分词输入如 `['重', '庆ABC']` 得到 `chong qing abc`。词典和算法沿用上游固定提交；细节及第三方数据许可见 [NOTICE.md](NOTICE.md)。MAP 可以使用普通读音或原有 `|reading|alternative|` 编码，转换仍按上游规则取首选读音。

任一 SQL 参数为 NULL 时返回 NULL；空字符串得到空字符串，空 batch 得到空列表。token 文档中不允许 NULL 元素，MAP 不允许 NULL 值。覆盖是每次调用的显式输入，可从业务表聚合为 MAP；没有 PostgreSQL suffix 表名、SPI 或跨连接可变词典缓存。持久化的拼音列需要在词典/覆盖规则改变后重新计算。

## 查询接口

`pinyin_matches` 接收**已经转换的拼音字段**和用户查询，返回布尔值：

```sql
SELECT pinyin_matches(pinyin_word_romanize('武汉黄鹤楼'), 'whh'); -- true
SELECT pinyin_matches('xi an', 'xi''an', 'full');               -- true
SELECT pinyin_matches('xian', 'xi''an', 'full');                -- false
SELECT pinyin_matches('chong qing shang ye yin hang',
                      'chongqingyinhang', 'full', 2);           -- true
```

签名：`pinyin_matches(pinyin, query [, mode [, slope [, generated_pinyin]]])`。默认 `mode='compat'`，`slope=0`，`generated_pinyin=false`。匹配是有序短语，可从字段任意音节开始；`slope` 是整段短语内允许跳过的音节**总数**，不支持倒序或位置交换。

| mode | 行为 |
| --- | --- |
| `compat` | 原有贪心拆分、逐音节前缀，`whh` → `w.* h.* h.*` |
| `full` | 完整音节精确匹配，支持调号/数字声调和 `ü`/`u:`/`v` 归一化 |
| `initials` | 首字母匹配 |
| `autocomplete` | 前面音节精确匹配，仅最后音节前缀匹配 |
| `auto` | 上游自动模式，规则见原项目查询模式说明 |

`full` 把 `ńg` 和 `ng2` 都识别为 `ng`。`auto` 解析 `ni3 whh` 时保持首音节精确，后三个字母匹配前缀。空格和直/弯单引号均为音节边界：`xi'an` 为 `xi an`，`xian` 保持一个音节。非法或空查询返回不匹配，未知 mode 和负 slope 抛出 SQL 错误；所有模式限制 256 个 Unicode 字符、64 个输出音节。匹配字段应使用转换函数产生的标准小写格式。

底层模式接口：

```sql
SELECT pinyin_regex_phrase_patterns('whh');
-- [w.*, h.*, h.*]
SELECT pinyin_regex_phrase_patterns_mode('xi''an', 'full');
-- [xi, an]
SELECT regexp_matches('xi an', pinyin_phrase('xi''an')); -- true
```

`pinyin_regex_phrase_patterns(query [, generated_pinyin])` 和 `pinyin_regex_phrase_patterns_mode(query, mode [, generated_pinyin])` 返回 `VARCHAR[]`。`generated_pinyin=true` 面向已有的 pipe 编码字段；新转换字段是普通音节，保持默认 false。

`pinyin_regex_phrase(query [, slope [, generated_pinyin]])`、`pinyin_regex_phrase_mode(query, mode [, slope [, generated_pinyin]])` 返回 **DuckDB RE2 正则字符串**；`pinyin_phrase(query [, slope])` 使用 full 模式。它们只接受 slope=0；需要正 slope 时使用 `pinyin_matches`。正则要求字段按单个空格分隔，通配符不会跨越音节。空/非法查询得到永不命中的 `a^`。

## 用 FTS 替代 pg_search

加载扩展后执行 [sql/fts.sql](sql/fts.sql)，建立示例表、FTS 索引与 `pinyin_search` 表宏：

```python
from pathlib import Path
con.execute(Path('sql/fts.sql').read_text())
print(con.sql("""
    SELECT id, content, score
    FROM pinyin_search('whh')
    ORDER BY score DESC, id
""").fetchall())
```

示例流程：对规范化拼音字段建立 FTS → 查询模式匹配索引词表并展开候选词 → BM25 的 OR 召回 → `pinyin_matches` 验证顺序、重复音节和总跳词数 → 应用层按 score 排序。不能直接把 `whh` 送入精确 term 的 BM25，否则会漏掉 `wu han huang`；也不能对同一前缀的候选词使用 AND。示例不截断展开结果，确保不因截断丢失命中；大词表的成本需要按实际数据测量。

索引关闭英文词干和停用词：`stemmer='none', stopwords='none', ignore='[^a-z0-9]+'`。FTS 负责 BM25，结果分数不承诺与 ParadeDB 一致，词法排序仍用 `ORDER BY pinyin, id`。示例仅针对普通音节字段；旧 pipe 编码字段应先规范化再使用此宏。

示例索引是静态快照。新增/更新/删除后，先维护 `pinyin` 列，再以相同参数 `PRAGMA create_fts_index(..., overwrite=true)` 重建。DuckDB 2.0 的新版 FTS 已有增量维护及 layered search 能力；是否可用取决于实际 FTS 构建和存储版本，见[上游说明](https://github.com/duckdb/duckdb-fts#usage)。本项目示例不依赖这些新接口，也不声称兼容未经验证的旧引擎。

## PostgreSQL 迁移边界与验证

`pdb.query`、`pdb.icu`、`@@@`、PostgreSQL DDL/索引访问方法和词典缓存管理不属于 DuckDB API。原 SQL 中的 `pinyin @@@ pinyin_regex_phrase(...)` 应迁移为 `pinyin_matches(...)` 或本例的 FTS 候选召回加匹配。`max_expansions` 不作为兼容参数伪装保留；本例采用完整词表展开。转换/匹配核心无需安装 FTS。

`make test-core` 检查继承的查询解析和可移植核心契约；`make test` 使用真实可加载二进制检查 SQL 类型、NULL、MAP、批量、跨向量和并行输入；`make test-fts` 强制执行官方 FTS 集成与快照重建检查，首次需要网络下载官方扩展。`make check` 检查格式和 Clippy。[CI](https://github.com/aiyou178/duck_pinyin/actions/workflows/ci.yml) 在 Linux、macOS、Windows 的 x86-64 和 ARM64 原生 runner 上构建并加载扩展。

0.1.1 的本地验证覆盖 47 项 Rust 测试，另在 DuckDB 2.0.0、2.0.1 上各执行 14 项 SQL/FTS 测试。用例包含 270,007 行并行扫描、超过 2,048 个成员的列表，以及 FTS 插入后重建。与 pg_pinyin 对照的 240,623 条字词输入和 123 个查询样例全部一致。

可用 `make benchmark` 测量转换、查询解析、匹配扫描和 FTS 检索；默认 100～100 万文档、1/4 线程、五轮。当前 FTS 宏存在 posting 与文档行数相乘的执行计划，因此默认只在千行以内测量其查询延迟，大规模仍测转换、扫描和索引构建。脚本保留原始计时、输入与二进制 SHA、独立命中校验、实际执行计划及可视化报告。协议与单独运行方式见 [benchmarks/README.md](benchmarks/README.md)。

在 Apple M4 Pro、DuckDB 2.0.1 上，0.1.1 用 4 线程转换百万行，逐字耗时 97.61 ms，逐词耗时 187.15 ms，吞吐分别达到 0.1 的 8.32 倍和 5.76 倍。首次逐词调用从 26.28 ms 增至 27.26 ms。[0.1 与 0.1.1 的同机对比和一致性报告](benchmarks/results/2026-12-02-v0.1.1/README.md) · [0.1 的 FTS 分规模测量与执行计划](benchmarks/RESULTS.md)

代码许可 MIT；随二进制分发的词组词典使用 CC-BY-SA-4.0，不能只带代码 LICENSE 而遗漏 `data/` 许可和归属文件。
