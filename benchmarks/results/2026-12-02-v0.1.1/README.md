# duck_pinyin 0.1 与 0.1.1 实测对比

在同一台 Apple M4 Pro 上，DuckDB 2.0.1 转换 100 万行文本，逐字从 811.83 ms 降到 97.61 ms，逐词从 1,078.37 ms 降到 187.15 ms。两个扩展均用 Rust 1.96.0 的 release 配置从源码构建。[0.1 源码](https://github.com/aiyou178/duck_pinyin/tree/3f92fbd1a11c5e321a681c05e7343892e3dc24ed) · [0.1.1 被测实现](https://github.com/aiyou178/duck_pinyin/tree/838e5678bd8601dabce4d2b7a28ac270ff1ee46e)

## 百万行热查询

每个操作先预热一次，取随后五轮的中位数，使用 4 个 DuckDB 线程。倍率为 0.1 耗时除以 0.1.1 耗时。批量转换按 256 篇文档预先分组，计时涵盖全部文档的转换与结果长度汇总。

| 操作 | 0.1 | 0.1.1 | 倍率 |
| --- | ---: | ---: | ---: |
| 逐字转换 | 811.83 ms | 97.61 ms | 8.32× |
| 逐词转换 | 1,078.37 ms | 187.15 ms | 5.76× |
| 批量逐词转换 | 3,682.31 ms | 546.80 ms | 6.73× |
| 查询模式解析 | 120.55 ms | 104.25 ms | 1.16× |
| 短语正则构建 | 185.44 ms | 171.60 ms | 1.08× |
| 全拼 `chongqingyinhang` 直接匹配 | 232.73 ms | 215.90 ms | 1.08× |
| 兼容模式 `whh` 直接匹配 | 209.05 ms | 190.10 ms | 1.10× |
| 非法查询直接匹配 | 48.14 ms | 58.21 ms | 0.83× |
| 仅读取输入长度 | 9.60 ms | 9.56 ms | 1.00× |

两个版本的 13 组搜索查询均通过独立的命中文档 ID 核对。FTS 使用官方构建 `623ee80e0b`。本轮在百万行上建了索引，FTS 搜索延迟仍按基准协议限于千行以内，本表只比较转换、解析和扫描。[FTS 执行计划与分规模测量](../../RESULTS.md)

## 首次调用

每个版本、每项操作各启动五个新进程，在扩展加载后测量第一条 SQL。下表为中位数，进程启动时间单列在原始数据中。两轮保留了操作系统文件缓存。

| 操作 | 0.1 | 0.1.1 |
| --- | ---: | ---: |
| 逐字转换 | 4.955 ms | 3.119 ms |
| 逐词转换 | 26.277 ms | 27.264 ms |
| 查询解析 | 1.433 ms | 1.339 ms |

## 与 pg_pinyin 的结果核对

从固定的 pg_pinyin 提交直接编译其 Rust 转写实现，以 44,435 个字典键和 196,188 个词典键为输入，分别对照 DuckDB SQL 的逐字、逐词结果。查询解析另用上游 SQL 测试中手工标注的 123 个期望结果。[pg_pinyin 源码](https://github.com/aiyou178/pg_pinyin/tree/21e2e0c6cc540302e54e3e24c86f9fb0ff833442)

| 对照项 | 输入数 | 0.1 差异数 | 0.1.1 差异数 |
| --- | ---: | ---: | ---: |
| 逐字 | 240,623 | 0 | 0 |
| 逐词 | 240,623 | 1 | 0 |
| 显式查询模式样例 | 65 | 0 | 0 |
| Auto 查询模式样例 | 58 | 6 | 0 |

例如 `人从众𠈌` 在 0.1 中漏掉了末尾的 `yu`，0.1.1 与上游均得到 `ren cong zhong yu`。性能数据只覆盖两个 DuckDB 扩展版本在这台机器上的表现。[0.1 一致性结果](parity-v0.1.json) · [0.1.1 一致性结果](parity-v0.1.1.json)

## 环境与复现

macOS 27.0.1 ARM64，14 逻辑 CPU、24 GiB 内存，Python 3.14.8。先运行 0.1，再运行 0.1.1。两轮使用种子 178 生成同一份合成语料，包含 999,752 个不同文本，输入 CSV 的 SHA-256 均为 `ad29ef73a36641e780b497b0de7d0f8fd84fef864231ddfaa41a35824587a955`。所有逐轮计时、输入和二进制哈希均在结果文件中。[0.1 原始计时](v0.1.json) · [0.1.1 原始计时](v0.1.1.json)

从仓库根目录使用装有 DuckDB 2.0.1 的 Python 环境。对待测的每份本机 release 二进制执行以下命令，分别选择新的输出目录。第二条命令需要能够读取固定提交的 pg_pinyin 本地仓库，并在发现差异时返回非零状态。[计时脚本](../../benchmark.py) · [一致性比对脚本](../../check_pg_parity.py)

```sh
extension=build/release/duck_pinyin.duckdb_extension
python benchmarks/benchmark.py --extension "$extension" --rows 1000000 \
  --threads 4 --repeats 5 --cold-runs 5 --seed 178 --output build/benchmarks/v0.1.1
python benchmarks/check_pg_parity.py ../pg_pinyin --extension "$extension"
```
