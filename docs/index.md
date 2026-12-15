# Rusk 0.2.0 を使う

Rusk 0.2.0 は競技プログラミング向けの言語処理系です。標準入力から整数列を読み、合計を出力する例を `main.rusk` に保存します。

```rusk
in n: Int;
in a(n): Vec<Int>;
wt a.sum();
```

## インストールする

Rust stable でソースからビルドする場合はリポジトリのルートで `cargo install --path . --locked` を実行します。実行ファイルの生成には Clang、提出用 C++ のコンパイルには C++20 対応コンパイラを使います。

Linux x86-64 用の配布アーカイブを利用する場合は、[Releases](https://github.com/rusklang/rusk/releases) から `rusk-0.2.0-x86_64-unknown-linux-gnu.tar.gz` とファイル名の末尾に `.sha256` が付いた検証用ファイルをダウンロードし、次の手順でインストールします。

```sh
(
  set -eu
  archive=rusk-0.2.0-x86_64-unknown-linux-gnu.tar.gz
  sha256sum --check "$archive.sha256"
  dest=$(mktemp -d)
  tar -xzf "$archive" -C "$dest" rusk rusk-0.1
  install -Dm755 "$dest/rusk" "$HOME/.local/bin/rusk"
  install -Dm755 "$dest/rusk-0.1" "$HOME/.local/bin/rusk-0.1"
  rm -f "$dest/rusk" "$dest/rusk-0.1"
  rmdir "$dest"
)
export PATH="$HOME/.local/bin:$PATH"
rusk --version
rusk --compat=0.1 --version
```

配布版では `rusk 0.2.0` と `rusk 0.1.1` が表示されます。ソースビルドの場合は、旧版を使うときに `RUSK_LEGACY` に 0.1.1 の実行ファイルのパスを指定します。

## 実行する

Clang が使える環境で次のコマンドを実行すると、合計の `10` が表示されます。

```sh
rusk compile main.rusk -o main
printf '4\n3 1 4 2\n' | ./main
```

`compile` は既定で最適化レベル `-O2` を使います。`rusk transpile main.rusk` で LLVM IR を確認できます。単一の C++20 ファイルを作る場合は `rusk transpile main.rusk --target cpp -o main.cpp` を使います。

合計が表示されたら、[チュートリアル](tutorial.md) で配列の一部を集計し、更新にも対応してみましょう。

## 関数を調べる

[API リファレンス](library/api.md) では、関数名のほか、引数の型や説明文から標準ライブラリを検索できます。コマンドラインでは `rusk search sum` を使います。

0.1.1 のプログラムを移すときは、[移行ガイド](migration-0.2.md) で代入と関数の引数を確認してください。通常の引数は配列も含めてコピーされます。呼び出し元を更新する場合は関数の仮引数に `ref` を付けます。

## 次に読む

- [変数と演算](language.md) と [入出力](io.md) で基本的な書き方を確認できます。
- [型とデータの構築](types.md)、[条件分岐と繰り返し](control-flow.md)、[関数とコピー](functions.md) には実行例があります。
- [実践例](practice.md) で連結性、最短経路の復元、区間内の関数合成を試せます。
- [コレクションとデータ構造](collections.md) と [アルゴリズム](algorithms.md) で問題に合う標準機能を探せます。
- [コマンドライン](cli.md) で C++20 の提出用ファイルの作り方や整形方法を確認できます。
