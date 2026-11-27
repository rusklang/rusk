# 導入と実行

RuskはソースをC++20へ変換する処理系です。生成したC++のコンパイルには、`__int128`に対応したGCCまたはClangを使います。

## GitHub Releasesから導入する

[GitHub Releases](https://github.com/shogo314/rusk_c/releases)でγ版のLinux x86-64用バイナリを配布します。Ubuntu 22.04でビルドしています。次の例は空の作業ディレクトリで実行してください。

```bash
version=0.0.1-gamma.1
archive="rusk-$version-x86_64-unknown-linux-gnu.tar.gz"
url="https://github.com/shogo314/rusk_c/releases/download/v$version"
curl -fLO "$url/$archive" &&
  curl -fLO "$url/$archive.sha256" &&
  sha256sum --check "$archive.sha256" &&
  tar -xzf "$archive" &&
  install -Dm755 rusk "$HOME/.local/bin/rusk"
export PATH="$HOME/.local/bin:$PATH"
rusk --version
```

GitHub CLIで配布ファイルを取得することもできます。上の `version` と `archive` を設定してから次を実行し、同じチェックサム検証・展開・インストールの手順に進んでください。

```bash
gh release download "v$version" --repo shogo314/rusk_c --pattern "$archive" --pattern "$archive.sha256"
```

版の表示は `rusk 0.0.1-gamma.1` です。新しいシェルでも使うには、シェルの設定で `~/.local/bin` を `PATH` に加えます。別のγ版を使うときは、その版を `version` に指定して同じ手順を実行します。

## ソースからビルドする

Rust stableとGitを用意し、使いたい版のタグを指定します。

```bash
git clone --branch v0.0.1-gamma.1 https://github.com/shogo314/rusk_c.git
cd rusk_c
cargo install --path . --locked
```

Cargoのインストール先（標準では `~/.cargo/bin`）を `PATH` に加えてください。開発中の版を試す場合は `main` を使います。

## 最初のプログラム

`main.rusk`を次の内容で作ります。

```rusk
in a, b: Int;
wt a + b;
```

C++への変換、コンパイル、実行を順に行います。

```bash
rusk compile main.rusk -o /tmp/main.cpp
g++ -std=c++20 -O2 /tmp/main.cpp -o /tmp/main
printf '10 32\n' | /tmp/main
```

出力：

```text
42
```

オンラインジャッジには生成した`/tmp/main.cpp`を提出します。実行時にRuskの処理系は必要ありません。

## 配列を入力する

```rusk
in n: Int;
in a(n): Vec<Int>;
wt a.sum();
```

入力：

```text
4
3 1 4 2
```

出力：

```text
10
```

`in`は変数の宣言を兼ねます。`a(n)`の`n`は配列の長さで、入力から長さを自動推定する記法ではありません。詳しくは[入出力](../library/input-output.md)を参照してください。

## 次に読む

[チュートリアル](tutorial.md)で共有と分岐を学べます。[コマンドライン](cli.md)には生成先や中間表現の出力方法、[対応機能](../reference/status.md)には実装範囲をまとめています。

動くプログラムはリポジトリの`examples/`にもあります。`examples/prototype/`は配列・探索・BFS・再帰、`examples/beta06/`はパターン分岐と最小・最大演算子の例です。[テスト](../development/verification.md)を実行する場合にはPythonなどの追加環境を使います。
