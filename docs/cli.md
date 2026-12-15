# コマンドライン

## 実行ファイルを作る

次の例はソースからビルドした場合の手順です。インストール済みの場合は `target/release/rusk` を `rusk` と読み替えます。

```sh
cargo build --release --locked
target/release/rusk --version
target/release/rusk compile examples/hello.rusk -o /tmp/rusk-example
/tmp/rusk-example
```

`compile` は Clang を呼び出して実行ファイルを作ります。`-o` を省略した場合は作業ディレクトリに `a.out`（Windows では `a.exe`）を作ります。使用する Clang は環境変数 `CLANG` で指定できます。LLVM IR を自分でリンクする場合、Linux では `clang program.ll -lm -o program` として累乗に使う数学ライブラリもリンクできます。最適化レベルは `-O0` と `-O2` から選べます。省略時は `-O2` です。

最初の例の実行ファイルは `42` と改行を出力します。`examples/character.rusk` を使うと `A` と改行を出力します。

## LLVM IR と提出用の C++20

`transpile` の出力形式は `--target` で指定します。`llvm-ir` が既定値です。`cpp` は標準ライブラリだけでビルドできる単一の C++20 ソースを生成します。`-o` を省略すると標準出力に書き出します。`transpile` の実行に Clang は不要です。

C++ の先頭には、コンパイラの版・公開元・ビルド時の Git リビジョンと変更の有無、および読み込んだ各入力ファイルの名前と全文を記録します。`--compact` は元ソースを JSON のみにして、生成コードの空行と字下げを省きます。Rusk プログラムからも `compiler_version()`、`compiler_source_url()`、`compiler_revision()`、`compiler_modified()` でビルド情報を取得できます。Git 情報のないソース配布では後二者は `None` です。

```sh
cargo run --locked -- transpile examples/hello.rusk --target llvm-ir -o /tmp/rusk-example.ll
cargo run --locked -- transpile examples/hello.rusk --target cpp --compact -o /tmp/rusk-example.cpp
c++ -std=c++20 -O2 /tmp/rusk-example.cpp -o /tmp/rusk-example-cpp
```

## 整形・依存関係・ライブラリ検索

| コマンド | 動作 |
|---|---|
| `rusk fmt main.rusk` | 整形結果を標準出力に表示 |
| `rusk fmt --check main.rusk` | 整形が必要なら失敗 |
| `rusk fmt --write main.rusk` | 整形結果で上書き |
| `rusk dependencies main.rusk` | 読み込むファイルの一覧を表示 |
| `rusk search sum` | 標準ライブラリを検索 |
| `rusk doc` | API 文書を生成 |

## 0.1.1 のプログラム

`rusk --compat=0.1 compile main.rusk -o main.cpp` は同梱した旧版を使います。通常の `compile` とは出力形式が異なります。[移行ガイド](migration-0.2.md) に共有とコピーの違いをまとめています。
