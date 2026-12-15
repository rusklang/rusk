# Rusk 0.2.0

Rusk は競技プログラミング向けの言語です。LLVM IR と Clang で実行ファイルを作成し、提出用に単一の C++20 ファイルも生成できます。通常の引数は配列も含めてコピーします。呼び出し元を更新する関数は、定義側で仮引数に `ref` を付けます。

## 使い方

`main.rusk` に次のプログラムを保存します。

```rusk
in a, b: Int;
wt a + b;
```

```sh
cargo build --release --locked
target/release/rusk compile main.rusk -o main
printf '10 32\n' | ./main
target/release/rusk transpile main.rusk --target cpp --compact -o main.cpp
```

この例は `42` を出力します。実行ファイルを作るには Clang が必要です。

## ドキュメント

- [インストール](docs/index.md)・[チュートリアル](docs/tutorial.md)・[コマンド一覧](docs/cli.md)・[0.1.1 からの移行](docs/migration-0.2.md)
- [変数と演算](docs/language.md)・[入出力](docs/io.md)・[型](docs/types.md)
- [文法](docs/grammar.md)・[演算子](docs/operators.md)・[型推論と寿命](docs/semantics.md)・[エラー](docs/errors.md)
- [パターン](docs/patterns.md)・[制御構文](docs/control-flow.md)・[関数とコピー](docs/functions.md)
- [コレクション](docs/collections.md)・[アルゴリズム](docs/algorithms.md)
- [競技プログラミングの実践例](docs/practice.md)・[ファイル分割](docs/modules.md)
- [コンパイラ](docs/compiler.md)・[標準ライブラリの拡張](docs/extending.md)・[検証と配布](docs/release-candidate.md)

処理系は [MIT](LICENSE) で配布します。生成した LLVM IR や C++20 ソースに含まれる Rusk 提供コードには [MIT-0](LICENSE-MIT-0) も適用できます。

## Linux x86-64 用の配布候補

旧版との比較に使う `target/rusk-c-reference` は [検証と配布](docs/release-candidate.md) の手順で用意します。

Python 3.12 以上、Git、Cargo・rustc（標準ライブラリのライセンスを含む rust-docs）、Clang、C++20 コンパイラを使います。次のコマンドは 0.2.0 のコミット済み HEAD と、指定したローカルリポジトリにある 0.1.1 の固定コミット `053343c` をクリーンな作業コピーに展開してビルドします。Cargo の依存がキャッシュ済みなら `--offline` を追加できます。

```sh
python3 tools/candidate.py .
```

`target/candidates/` に検証済みのアーカイブと対応する `.sha256` ができます。配布先では同じディレクトリで `sha256sum -c <アーカイブ名>.sha256` を実行してから展開し、`rusk` と `rusk-0.1` を同じ場所に置きます。`candidate.json` に両コンパイラのコミット・版・SHA-256 とビルドに使った Rust の情報、`THIRD-PARTY-LICENSES/` に双方の依存ライセンスを収録します。作成時の検証では、展開先の `rusk compile`、単一 C++20 出力、`rusk --compat=0.1 compile` で同じ入力を処理し、互換経路の生成コードも旧版の直接実行と照合します。さらに固定した 0.1.1 の `tests/cli.rs` をそのままビルドし、両方のビルド用チェックアウトを取り除いてから、展開済みの `rusk --compat=0.1` に対して通常・無最適化の両設定で実行します。

配布候補の互換経路で旧回帰を一括検証するには次を実行します。元の 0.1.1 の Rust テストをビルドし、結合テストから呼ぶ CLI を、展開した候補の `rusk --compat=0.1` に向けます。単体テストと Python テストは固定した 0.1.1 のチェックアウトで実行します。通常は除外される AtCoder のケースも含め、ケース名を台帳と照合します。失敗した結合テストは固定版の CLI でも再実行し、それぞれのログを保存します。

```sh
python3 -B tests/legacy_package.py target/rusk-c-reference /path/to/candidate.tar.gz --resume
```

`legacy_package.py` は配布物の SHA-256 ごとに `results.json`（各テスト）と `summary.json`（件数と失敗内容）を保存します。失敗は固定版の直接実行で再検査し、アサーションの位置とメッセージを照合します。既定では固定版でも同じ失敗があれば終了コードに反映します。配布候補で `--match-pinned-baseline` を指定すると、通常・最適化無効それぞれの合格件数、合格したテスト名の一覧の SHA-256、失敗したテスト名、固定版で再現した診断が記録とすべて一致した場合に成功します。最初の全件実行の集計を `compatibility/0.1.1/package-regressions.json` に収録しています。通常設定は979/983件、最適化無効の追加検査は568/574件が成功し、失敗した全件で固定版の診断と一致しました。

配布候補の互換経路を ASan・LSan・UBSan で検査するには、`python3 -B tests/legacy_sanitizers.py target/rusk-c-reference /path/to/candidate.tar.gz` を使います。固定版のメモリ検査103件と、別の旧回帰で検証していた言語機能のサンプル1件を実行し、旧版の検証用ソース49本をすべて含むことを確認します。同じソースの複数入力は1度コンパイルした実行ファイルで検査します。結果は `target/legacy-regressions/<アーカイブのSHA-256>/sanitizers.json` にケース番号・元ソース名とともに保存します。候補 `f6c9ff0` では104件すべてが成功しました。

ログは `target/legacy-regressions/<アーカイブのSHA-256>/` にあります。`--resume` は同じアーカイブで全件の成功を確認できるスイートを再利用します。 全スイートの終了後、同じ場所の `results.json` に個別ケースの成否と失敗ケースの固定版での結果を記録します。

## API リファレンスを生成する

Python 環境に `python3 -m pip install -r requirements-docs.txt` で依存関係を入れ、`python3 -m mkdocs serve` で[移行ガイド](docs/migration-0.2.md)と標準 API の検索ページを確認できます。静的ファイルは `python3 -m mkdocs build --strict` で `target/site/` に生成します。ビルド済みのコンパイラーを使う場合は `RUSK=target/release/rusk` を指定します。

### 旧版と開発版を切り替える

版別プレビューには、正式版の全タグを取得した信頼できる `rusklang/rusk` のチェックアウトを使います。各タグのビルドスクリプトと MkDocs フックが実行されます。

```sh
python3 tools/build_versioned_docs.py --history .
python3 -m http.server --directory target/docs-site --bind 127.0.0.1
```

`/dev/` は現在の開発版、`/v0.1.1/` は固定版です。`/` と `/latest/` は最新の正式版を開きます。開発版だけにあるページは版名のない URL から開発版へ転送します。各版の API はその版のコンパイラから生成し、ソースリンクのリビジョンを照合します。CI では `docs-preview` に保存します。公式の文書ワークフローでは main から Pages に公開します。

## テスト

`bash tests/run.sh --shard 1/3` でプログラムを 3 分割した最初の組を実行できます。`2/3` と `3/3` も実行すると全件を網羅します。`tests/verify.py` の `compare`・`compact`・`sanitizers` でも同じ指定が使えます。`--group` を併用すると指定したグループだけを分割します。`compare` のグループ外の検証は、グループ指定のない最初の組で実行します。省略時は従来どおり全件を実行します。分割数が対象数を超えるとエラーになります。

`bash tests/run.sh` で入出力と実行時エラーをテストします。`tests/cases/<名前>/` に `main.rusk` と、ケースごとの期待標準出力 `<ケース名>.out` を置きます。たとえば GCD は `tests/cases/gcd/main.rusk` と `both_nonzero.out` などを使います。

- 標準入力が必要なら、同じケース名の `.in` を置きます。省略時は空の標準入力を渡します。
- 実行時エラーを期待するなら、同じケース名の `.err` に期待標準エラーを書きます。読み込み先の絶対パスにはリポジトリの位置を表す `@ROOT@/` が使えます。終了コード `1` も照合します。`.err` の省略時は、標準エラーが空で終了コードが `0` であることを確認します。
- `.out` には改行を含む期待標準出力を書きます。標準出力が空なら空ファイルを置きます。

各 `main.rusk` を `compile`、`compile -O0`、`transpile` 経由で実行ファイルにし、それぞれを同じディレクトリ内の全ケースに使います。

Rusk 0.1.1 から移植した統合テストもあります。反復は添字範囲で書き、格子最短路・最長共通部分列・剰余累乗の例では、旧版と同じ標準関数を呼び出して結果を照合します。

| 移植元 | 0.2.0 のテスト |
|---|---|
| `verification/library_checker/static_range_sum.test.rusk` | [累積和](tests/cases/static_range_sum/main.rusk) |
| `verification/aoj/alds1_4_b.test.rusk` | [二分探索](tests/cases/binary_search/main.rusk) |
| `verification/aoj/dpl_1_a.test.rusk` | [硬貨の最小枚数](tests/cases/coin_change/main.rusk) |
| `examples/algorithms/pow_mod.rusk` | [剰余累乗](tests/cases/modular_power/main.rusk) |
| `verification/aoj/alds1_10_c.test.rusk` | [最長共通部分列](tests/cases/longest_common_subsequence/main.rusk) |
| `examples/algorithms/grid_bfs.rusk` | [グリッド BFS](tests/cases/grid_bfs/main.rusk) |

### 旧版との実行性能比較

`python3 tests/verify.py compact` は、各プログラムの C++20 を通常と短縮の両方で出力します。元ソースの JSON が保たれ、ファイルが短くなったことを確認してから、短縮版をコンパイルして標準出力・標準エラー・終了コードを照合します。

`python3 tests/allocation_counts.py target/release/rusk` は Linux x86-64 で LLVM と C++20 の生成コードをそれぞれ `-O0`・`-O2` で実行します。GNU ld の `--wrap` で生成オブジェクトからの malloc・calloc・realloc・new・new[] 呼び出しを数え、算術、短絡評価、列挙型の判定、整数と文字のコピーでは 0 回、対照用の可変長配列では 1 回以上になることを確認します。標準入出力など共有ライブラリ内部の確保は計測対象外です。

`python3 tests/verify.py benchmark --reference target/rusk-c-reference` は、同じ入力を 0.2.0 の移植済みプログラムと固定した 0.1.1 の元プログラムに与えます。コンパイルは計測前に行い、各実行の出力を入力から計算した正答と照合します。旧版のチェックアウトにはビルド済みの `target/release/rusk` が必要です。UnionFind は131,072頂点を段階的に併合し、各併合の直前と直後の連結判定を含む393,213クエリで計測します。

各経路を一度ウォームアップした後、実行順を入れ替えながら5回測定し、実行時間とピーク RSS の中央値を表示します。コンパイル時間は含めません。

### 0.2.0 への移行検証

コピーと参照渡し、C++ extern、コマンドの違いは[0.2.0 への移行ガイド](docs/migration-0.2.md)を参照してください。旧版 Rusk 0.1.1 の API、演算子、仕様への参照、検証ソースを [互換性台帳](compatibility/0.1.1/) に保存しています。レビュー結果とテスト根拠は `evidence.json` に登録します。同一ソースで意図的な仕様差を検証するケースは、旧版に固有の期待出力・診断をケースディレクトリ内の `v0.1/` に置きます。レポートには標準 API の公開・内部別と、検証ソースのジャッジ・回帰スイート別の内訳を表示します。未登録の項目は `pending` として数え、現行の処理系に該当する機能がすでにある場合も、確認が済むまでは未確認として扱います。

```sh
python3 tests/compatibility.py report
python3 tests/compatibility.py check target/rusk-c-reference --require-complete
```

`check` にはコミット `053343c923d511be2cb94cc07d18a0c5c71cb151` のチェックアウトと、そのチェックアウトでビルドした `target/release/rusk` が必要です。個々の回帰ケースは `regression-cases.tsv` に記録します。`check` と `snapshot` は Cargo のテストバイナリをビルドし、libtest の一覧（通常・ignore）と Python の unittest の一覧を取得します。旧版の文書テストを読み込むため、同じ Python 環境で `python3 -m pip install -r target/rusk-c-reference/requirements-docs.txt` を実行してください。`report` は保存済みの台帳だけで実行できます。AtCoder のマクロ生成テストは対応する解答のサンプル検証から集計し、それ以外の個別テストはケース単位で根拠を登録します。

旧版のソースやコマンドをそのまま使う場合は、`rusk --compat=0.1` で Rusk 0.1.1 に処理を渡せます。`RUSK_LEGACY` に 0.1.1 の実行ファイルを指定できます。省略時は 0.2.0 の実行ファイルと同じディレクトリにある `rusk-0.1` を使います。この経路の `compile` は旧版の C++20 出力を使います。

```sh
RUSK_LEGACY=/path/to/rusk-0.1.1 target/release/rusk --compat=0.1 compile main.rusk -o main.cpp
```

### 旧版の共有を使うコードの移植

0.1 の `a := b` は、以後の更新が両方の名前から見えるようにします。0.2.0 の `a = b` はその時点の値をコピーします。旧ソースで何を共有していたかに応じて書き換えます。

| 旧版で共有を使う目的 | 0.2.0 での書き方 |
|---|---|
| 関数で呼び出し元の変数を更新する | 定義を `fn update(ref x: Int) { x = 5; }` とし、呼び出し側は `update(x);` と書く。 |
| 関数が返す配列要素を通じて元の配列を更新する | 配列と添字を更新関数に渡す。たとえば `fn set_first(ref a: Vec<Int>, value: Int) { a[0] = value; }` と書ける。 |
| 複数の場所から同じ値を指し、実行中に共有先を変える | 値は配列に一つずつ格納し、利用する側は添字を持つ。共有先を変えるときは添字を代入し、中身を変えるときはその添字の要素を更新する。 |
| 後の更新から独立した値を保持する | `let saved = value;` と書く。配列の入れ子もコピーされる。 |

旧版の回帰プログラムと移植後のコードを対で収録しています。[関数・戻り値の移植例](tests/cases/ref_migration/)では配列の更新と置き換えを、[共有先を変更する移植例](tests/cases/rebind_slots/)では添字による共有を扱います。各例の `v0.1/main.rusk` を旧版で、`main.rusk` を 0.2.0 で実行し、同じ入力について出力を照合します。

### 公開問題

[Library Checker の解答](verification/library_checker/) は 0.2.0 の実行ファイルを公式チェッカーで検証します。引数で解答を指定しない場合は、旧版の台帳にある全 18 解答が揃っていることも検査します。CI と同じジェネレーターのリビジョンは `5994acc0f088a2fe84e8cc854a671053a9bfbaf6` です。生成済みの入力・正解・チェッカーを含むチェックアウトを `--problems` に渡します。

```sh
cargo build --release --locked
python3 tests/library_checker.py --list-problems
python3 tests/library_checker.py --problems /path/to/generated-library-checker-problems
python3 tests/library_checker.py --problems /path/to/generated-library-checker-problems --backend cpp
```

[AOJ の解答](verification/aoj/) と [AtCoder の解答](examples/atcoder/) の移植状況は互換性台帳で追跡しています。検証対象は旧版の AOJ 53解答・AtCoder 128解答です。[原文からの変更点](docs/migration-0.2.md#ジャッジ用解答の移植)も記録しています。AOJ のサンプルはローカルの `~/procon-statements/aoj/problems` にある JSON を使います。AtCoder は旧版の固定リビジョンからサンプルを読みます。すべての解答が揃っていることを検査します。

```sh
python3 tests/judge_samples.py aoj
python3 tests/judge_samples.py atcoder --reference target/rusk-c-reference
```
