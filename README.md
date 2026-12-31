# Rusk 0.3.2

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

## Crumb でコンパイルする

0.3.2 では [Crumb v0.1.0](https://github.com/rusklang/crumb/releases/tag/v0.1.0) を使う実験的なバックエンドを追加しました。Linux x86-64 で `crumb` と Clang を `PATH` に置くと、次のコマンドで試せます。

```sh
target/release/rusk compile main.rusk --backend crumb -o main
printf '10 32\n' | ./main
target/release/rusk transpile main.rusk --target crumb -o main.crumb
```

`.crumb` の出力には Rusk だけで十分です。実行ファイルを作るときの設定は [CLI](docs/cli.md) を参照してください。

## ドキュメント

- [インストール](docs/index.md)・[チュートリアル](docs/tutorial.md)・[コマンド一覧](docs/cli.md)
- [0.3.0 からの移行](docs/migration-0.3.1.md)・[0.2.4 からの移行](docs/migration-0.3.md)・[0.1.1 からの移行](docs/migration-0.2.md)
- [変数と演算](docs/language.md)・[入出力](docs/io.md)・[型](docs/types.md)
- [文法](docs/grammar.md)・[演算子](docs/operators.md)・[型推論と寿命](docs/semantics.md)・[エラー](docs/errors.md)
- [パターン](docs/patterns.md)・[制御構文](docs/control-flow.md)・[関数とコピー](docs/functions.md)・[トレイト](docs/traits.md)
- [コレクション](docs/collections.md)・[アルゴリズム](docs/algorithms.md)
- [競技プログラミングの実践例](docs/practice.md)・[ファイル分割](docs/modules.md)
- [コンパイラ](docs/compiler.md)・[標準ライブラリの拡張](docs/extending.md)・[検証と配布](docs/release-candidate.md)

処理系は [MIT](LICENSE) で配布します。生成した LLVM IR や C++20 ソースに含まれる Rusk 提供コードには [MIT-0](LICENSE-MIT-0) も適用できます。

## Linux x86-64 用の配布候補

Linux x86-64 で Rust stable（rust-docs を含む）、Python 3.12 以上、Git、Clang、C++20 コンパイラを用意します。`python3 tools/candidate.py` はコミット済みの HEAD をビルドし、展開検査を行い、`target/candidates/` にアーカイブと SHA-256 を保存します。依存クレートが揃っている場合は `--offline` を追加できます。[検証と配布の手順](docs/release-candidate.md) を参照してください。

## API リファレンスを生成する

Python 環境に `python3 -m pip install -r requirements-docs.txt` で依存関係を入れ、`python3 -m mkdocs serve` で[移行ガイド](docs/migration-0.3.1.md)と標準 API の検索ページを確認できます。静的ファイルは `python3 -m mkdocs build --strict` で `target/site/` に生成します。ビルド済みのコンパイラーを使う場合は `RUSK=target/release/rusk` を指定します。

### 旧版と開発版を切り替える

版別プレビューには、正式版の全タグを取得した信頼できる `rusklang/rusk` のチェックアウトを使います。各タグのビルドスクリプトと MkDocs フックが実行されます。

```sh
python3 tools/build_versioned_docs.py --history .
python3 -m http.server --directory target/docs-site --bind 127.0.0.1
```

`/dev/` は現在の開発版、`/v0.1.1/` は固定版です。`/` と `/latest/` は最新の正式版を開きます。開発版だけにあるページは版名のない URL から開発版へ転送します。各版の API はその版のコンパイラから生成し、ソースリンクのリビジョンを照合します。CI では `docs-preview` に保存します。公式の文書ワークフローでは main から Pages に公開します。

## テスト

`python3 tools/test.py --suite local` で整形、Clippy、Rust と Python のテスト、CLI、API、定義時検査、通常版と短縮版を検証します。`python3 tests/verify.py matrix --jobs 4` で自動生成分を含む全ケースを両バックエンド、通常版・短縮版、`-O0`・`-O2` の 8 通りで検査できます。

`bash tests/run.sh --shard 1/3` でプログラムを 3 分割した最初の組を実行できます。`2/3` と `3/3` も実行すると全件を網羅します。`tests/verify.py` の `compact`・`sanitizers` でも同じ指定が使えます。`--group` を併用すると指定したグループだけを分割します。省略時は従来どおり全件を実行します。分割数が対象数を超えるとエラーになります。

`bash tests/run.sh` で入出力と実行時エラーをテストします。`tests/cases/<名前>/` に `main.rusk` と、ケースごとの期待標準出力 `<ケース名>.out` を置きます。たとえば GCD は `tests/cases/gcd/main.rusk` と `both_nonzero.out` などを使います。

- 標準入力が必要なら、同じケース名の `.in` を置きます。省略時は空の標準入力を渡します。
- 実行時エラーを期待するなら、同じケース名の `.err` に期待標準エラーを書きます。読み込み先の絶対パスにはリポジトリの位置を表す `@ROOT@/` が使えます。終了コード `1` も照合します。`.err` の省略時は、標準エラーが空で終了コードが `0` であることを確認します。
- `.out` には改行を含む期待標準出力を書きます。標準出力が空なら空ファイルを置きます。

各 `main.rusk` を `compile`、`compile -O0`、`transpile` 経由で実行ファイルにし、それぞれを同じディレクトリ内の全ケースに使います。

### 実行性能の比較

`python3 tests/verify.py benchmark` で LLVM の `-O0` と `-O2`、提出用 C++20 の `-O2` を同じ入力で測定します。

### 公開問題

[Library Checker の解答](verification/library_checker/) は 0.3.2 の実行ファイルを公式チェッカーで検証します。引数で解答を指定しない場合は、検証対象の全 24 解答が揃っていることも検査します。CI と同じジェネレーターのリビジョンは `5994acc0f088a2fe84e8cc854a671053a9bfbaf6` です。生成済みの入力・正解・チェッカーを含むチェックアウトを `--problems` に渡します。

```sh
cargo build --release --locked
python3 tests/library_checker.py --list-problems
python3 tests/library_checker.py --problems /path/to/generated-library-checker-problems
python3 tests/library_checker.py --problems /path/to/generated-library-checker-problems --backend cpp
```

[AOJ の解答](verification/aoj/) は `~/procon-statements/aoj/problems`、[AtCoder の解答](examples/atcoder/) は [サンプル集](verification/atcoder.json) を使います。対象一覧は [problems.tsv](verification/problems.tsv) にあります。

```sh
python3 tests/judge_samples.py aoj
python3 tests/judge_samples.py atcoder
python3 tools/test.py --suite public
```
