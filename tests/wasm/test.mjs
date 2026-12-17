import assert from 'node:assert/strict';
import { createReadStream } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { chromium } from 'playwright-core';

const platform = process.argv[2];
assert.ok(['wasm_eh', 'wasm_threads'].includes(platform), 'specify wasm_eh or wasm_threads');
const threaded = platform === 'wasm_threads';
const bundle = threaded ? 'threads' : 'base';
const engine = (process.env.DUCKDB_VERSION || 'v2.0.1').replace(/^v/, '');
const packages = { '2.0.0': 'duckdb-wasm-2-0-0', '2.0.1': '@duckdb/duckdb-wasm' };
assert.ok(Object.hasOwn(packages, engine), `unknown DuckDB-Wasm test engine ${engine}`);
const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '../..');
const version = (await readFile(join(root, 'VERSION'), 'utf8')).trim();
const dist = dirname(createRequire(import.meta.url).resolve(packages[engine]));
const extension = 'duck_pinyin.duckdb_extension.wasm';
const artifact = process.env.DUCK_PINYIN_WASM_EXTENSION ||
  join(root, 'build', platform, 'extension/duck_pinyin', extension);
const extensionBytes = await readFile(artifact);
assert.ok(WebAssembly.validate(extensionBytes));

const api = await build({
  stdin: { contents: `export * from ${JSON.stringify(packages[engine])}`, resolveDir: here },
  bundle: true, format: 'iife', globalName: 'duckdb', write: false,
});
const assets = new Set([`duckdb-${bundle}.wasm`, `duckdb-browser-${bundle}.worker.js`]);
if (threaded) assets.add('duckdb-browser-threads.pthread.worker.js');
let fetched = false;
const server = createServer((req, res) => {
  const path = new URL(req.url, 'http://localhost').pathname;
  res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
  if (path === '/') {
    res.setHeader('Content-Type', 'text/html');
    res.end('<script src="/api.js"></script>');
  } else if (path === '/api.js') {
    res.setHeader('Content-Type', 'text/javascript');
    res.end(api.outputFiles[0].contents);
  } else if (assets.has(path.slice(1))) {
    res.setHeader('Content-Type', path.endsWith('.wasm') ? 'application/wasm' : 'text/javascript');
    createReadStream(join(dist, path.slice(1))).pipe(res);
  } else if (path === `/repository/v${engine}/${platform}/${extension}`) {
    fetched = true;
    res.setHeader('Content-Type', 'application/wasm');
    res.end(extensionBytes);
  } else {
    res.writeHead(404).end();
  }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
let stage = 'starting Chromium';
const deadline = setTimeout(() => {
  console.error(`Timed out ${stage} on DuckDB ${engine} ${platform}`);
  void browser?.close();
}, 120_000);
try {
  browser = await chromium.launch({ executablePath: process.env.CHROME_PATH });
  const page = await browser.newPage();
  page.on('pageerror', error => console.error('Browser error', error));
  page.on('console', msg => {
    if (msg.type() === 'error') console.error(msg.text());
  });
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  stage = 'opening DuckDB';
  await page.evaluate(async ({ bundle, threaded }) => {
    const url = path => new URL(path, location.href).href;
    const worker = new Worker(url(`duckdb-browser-${bundle}.worker.js`));
    const db = new duckdb.AsyncDuckDB(new duckdb.VoidLogger(), worker);
    await db.instantiate(url(`duckdb-${bundle}.wasm`),
      threaded ? url('duckdb-browser-threads.pthread.worker.js') : null);
    await db.open({ allowUnsignedExtensions: true, extensionRepository: url('/repository'),
                    maximumThreads: threaded ? 4 : 1 });
    const connection = await db.connect();
    window.query = async sql => (await connection.query(sql)).toArray().map(row => row.toJSON());
  }, { bundle, threaded });
  const query = sql => {
    stage = `running ${sql.trim().slice(0, 100)}`;
    return page.evaluate(sql => window.query(sql), sql);
  };
  assert.deepEqual(await query('PRAGMA platform'), [{ platform }]);
  assert.deepEqual(await query('SELECT version() AS engine'), [{ engine: `v${engine}` }]);
  await query('INSTALL duck_pinyin');
  await query('LOAD duck_pinyin');
  assert.ok(fetched, 'DuckDB must load the module served by the test repository');
  assert.deepEqual(await query(`SELECT extension_version, loaded FROM duckdb_extensions()
                                 WHERE extension_name='duck_pinyin' AND loaded`),
                   [{ extension_version: version, loaded: true }]);
  // First use of the embedded dictionary on more than two row groups.
  if (threaded) assert.ok((await query("SELECT current_setting('threads')::INT AS n"))[0].n > 1);
  await query(`CREATE TABLE docs AS SELECT CASE WHEN i%2=0 THEN '重庆' ELSE '银行' END AS title
               FROM range(300000) t(i)`);
  assert.deepEqual(await query(`SELECT count(*) FILTER (WHERE pinyin_word_romanize(title)='yin hang')::INT AS hits
                                FROM docs`), [{ hits: 150000 }]);
  const catalog = await query(`SELECT function_name, len(parameters)::INT AS arity, description, comment,
                                      examples[1] AS example FROM duckdb_functions()
                                WHERE function_type='scalar' AND starts_with(function_name, 'pinyin_')`);
  assert.equal(catalog.length, 39);
  assert.equal(new Set(catalog.map(row => row.function_name)).size, 20);
  for (const row of catalog) {
    assert.ok(row.description && row.comment && row.example && row.arity, row.function_name);
    assert.equal((await query(row.example)).length, 1, row.example);
  }
  assert.deepEqual(await query(`SELECT pinyin_char_romanize('重庆银行') AS chars,
    pinyin_word_romanize('重庆银行') AS words, pinyin_word_romanize('音乐') AS music,
    pinyin_matches(words,'chongqingyinhang','full') AS full,
    pinyin_matches(words,'cqyh','initials') AS initials, pinyin_matches(words,'cqyq','initials') AS miss,
    pinyin_word_romanize_batch(['银行',NULL,'重庆']) IS NOT DISTINCT FROM ['yin hang',NULL,'chong qing'] AS batch,
    pinyin_word_romanize(NULL) AS missing`),
    [{ chars: 'zhong qing yin xing', words: 'chong qing yin hang', music: 'yin yue',
       full: true, initials: true, miss: false, batch: true, missing: null }]);
  assert.deepEqual(await query(`SELECT pinyin_matches(
    pinyin_word_romanize('退款规则'), 'tuikuanguize', 'full') AS matched`), [{ matched: true }]);
  assert.deepEqual(await query(`SELECT
    pinyin_word_romanize('广东省东莞市莞城街道') AS polyphone,
    pinyin_english_stem('Running') AS stemmed,
    pinyin_word_romanize_english('上海 Café 的 running databases 指南') AS eng,
    pinyin_initials('中国银行北京分行') AS initials,
    regexp_matches(pinyin_initials('中国银行北京分行'), pinyin_initials_phrase('zgyh')) AS initials_hit,
    pinyin_word_romanize_filtered('中国银行的信用卡业务') AS filtered`),
    [{ polyphone: 'guang dong sheng dong guan shi guan cheng jie dao',
       stemmed: 'run',
       eng: 'shang hai cafe de run databas zhi nan',
       initials: 'z g y h b j f h',
       initials_hit: true,
       filtered: 'zhong guo yin hang xin yong ka ye wu' }]);
  await assert.rejects(query("SELECT pinyin_word_romanize_tokens(['重庆',NULL])"), /NULL list elements/i);
  assert.deepEqual(await query("SELECT pinyin_word_romanize('银行') AS value"), [{ value: 'yin hang' }]);
  console.log(`DuckDB v${engine} ${platform}: duck_pinyin ${version}, 39 catalog examples and vector queries passed`);
} finally {
  clearTimeout(deadline);
  await browser?.close();
  server.close();
}
