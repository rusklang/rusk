# コマンドライン

`rusk --version`（`-V`）で実行中の版を調べます。0.3.2 の構文は `rusk コマンド オプション 引数` です。`rusk help`、`rusk -h`、`rusk --help` は一覧、`rusk help compile` と `rusk compile --help` は個別の説明を表示します。各コマンドにも `-h` と `--help` があります。

以下では [入門](index.md) の `main.rusk` を使います。リポジトリから `cargo build --release --locked` でビルドした場合、コマンド先頭の `rusk` を `target/release/rusk` に読み替えます。

## 実行ファイルを作る

`rusk compile [OPTIONS] FILE` は LLVM IR を生成し、Clang に標準入力から渡してリンクします。プログラムは別のコマンドとして起動します。

```sh
rusk compile main.rusk -o main
printf '4\n3 1 4 2\n' | ./main
```

| 指定 | 意味 |
|---|---|
| `-o PATH`、`--output PATH` | 実行ファイルの保存先。既定は作業ディレクトリの `a.out`（Windows は `a.exe`） |
| `--backend llvm` | Rusk が直接 LLVM IR を生成する。省略時はこちら |
| `--backend crumb` | 外部の Crumb を使って LLVM IR を生成する（0.3.2） |
| `-O0` | Clang の最適化を無効にする。試行中にリンクまでの時間を短縮したい場合に使う |
| `-O2` | Clang の最適化を有効にする。省略時はこちら。`-O 2` とも書ける |

`CLANG` には使用する実行ファイルの名前かパスを指定できます。空文字列または未設定なら `clang` を使います。オプションを含むシェルコマンドは渡せません。`could not start` が出たら `clang --version` と `PATH` を確認してください。

## LLVM IR と C++20 を生成する

`rusk transpile [OPTIONS] FILE` は生成コードを標準出力に書きます。LLVM IR を短縮する場合だけ、生成時に Clang が必要です。

| 指定 | 意味 |
|---|---|
| `--target llvm-ir` | LLVM IR のテキストを出力する。省略時はこちら |
| `--target cpp` | 単独でコンパイルできる C++20 ソースを出力する |
| `-o PATH`、`--output PATH` | 標準出力の代わりにファイルへ保存する |
| `--compact` | LLVM IR または C++20 を短縮し、元ソースの記録を JSON にまとめる |

```sh
rusk transpile main.rusk --target llvm-ir -o main.ll
rusk transpile main.rusk --compact -o short.ll
clang -O2 main.ll -lm -o main-llvm
rusk transpile main.rusk --target cpp --compact -o main.cpp
c++ -std=c++20 -O2 main.cpp -o main-cpp
```

LLVM IR と C++ の先頭には、入力ファイルと `include` で読み込んだ各ファイルのパスと原文がコメントとして入ります。LLVM IR では `;| ` に続いて原文を表示し、`; Rusk source JSON: ` に続く JSON の `name` と `text` からファイル名と改行を含む原文を復元できます。どちらの出力でも `--compact` を指定すると、元ソースは JSON だけに残ります。生成ファイルを共有する前に、パスやコメントに公開したくない情報が含まれていないか確認してください。

LLVM IR の `--compact` は `CLANG` で指定した Clang に `-Oz -S -emit-llvm` を渡します。最適化前後の IR から空行・字下げ・説明コメントを除き、バイト数が少ない方を出力します。最適化後の IR は生成環境のターゲットや LLVM の版に依存するため、同じ Clang でのコンパイルを推奨します。Clang の呼び出しに失敗するとエラーになります。

Linux で LLVM IR を自分でリンクするときは数学ライブラリを `-lm` で指定します。`-O2` は上の例では各外部コンパイラのオプションです。`transpile` には最適化レベルの指定はありません。

### オンラインジャッジに提出する

1. ジャッジが C++20 を受け付けること、使用可能なコンパイラとソースサイズ上限を確認します。
2. 上の手順で `main.cpp` を生成し、提出先に近い設定でコンパイルします。元のプログラムを編集したら再生成します。
3. 問題の入力例を `sample.in`、期待出力を `sample.out` に保存し、次のように両経路の出力を照合します。浮動小数点の許容誤差や複数の正解がある問題では、問題ごとの判定方法に従ってください。
4. 提出言語で C++20 を選び、`main.cpp` 全体を提出します。対話問題は [入出力モード](io.md) も確認してください。

```sh
./main-llvm < sample.in > llvm.out
./main-cpp < sample.in > cpp.out
diff -u sample.out llvm.out
diff -u sample.out cpp.out
wc -c main.cpp
```

生成物には処理系の版、公開元、ビルド時の Git リビジョンと変更の有無、読み込んだファイル名と全文が含まれます。**`--compact` でも元ソースは残ります。** コメントや取り込み先も含めて公開してよい内容か確認してください。Rusk からも `compiler_version()`、`compiler_source_url()`、`compiler_revision()`、`compiler_modified()` で処理系の情報を取得できます。Git 情報がなければ後二者は `None` です。

## Crumb を生成する（0.3.2）

[Crumb 0.1.0](https://rusklang.github.io/crumb/v0.1.0/) を利用できます。Linux x86-64 では [配布ページ](https://github.com/rusklang/crumb/releases/tag/v0.1.0) からアーカイブと検証ファイルをダウンロードし、次のように展開します。

```sh
archive=crumb-0.1.0-x86_64-unknown-linux-gnu.tar.gz
sha256sum --check "$archive.sha256"
mkdir -p crumb-install
tar -xzf "$archive" -C crumb-install
export PATH="$PWD/crumb-install:$PATH"
crumb --version
```

`crumb` と Clang が `PATH` にあれば、次のコマンドで実行ファイルを作れます。

```sh
rusk compile examples/hello.rusk --backend crumb -o hello
./hello
```

Crumb を別の場所にビルドした場合は、環境変数 `CRUMB` に実行ファイルのパスを指定します。空文字列または未設定なら `PATH` 上の `crumb` を使います。

```sh
CRUMB=../crumb/target/release/crumb rusk compile examples/hello.rusk --backend crumb -o hello
```

中間ファイルは不要です。Crumb がエラーを返した場合は診断を標準エラー出力に表示し、リンク前に終了します。診断にある `-:行:列` は標準入力で渡した Crumb の位置です。

中間ファイルを調べるには `rusk transpile --target crumb` で Crumb のテキストを保存します。Rusk だけで生成でき、検証と LLVM IR への変換には別途 `crumb` が必要です。x86-64 Linux では次の手順で試せます。

```sh
rusk transpile examples/hello.rusk --target crumb -o hello.crumb
crumb hello.crumb -o hello.ll
clang -Xclang -llvm-verify-each -O2 hello.ll -lm -o hello
./hello
```

`42` と改行が表示されます。出力には診断に使うファイル名が含まれます。

実験中の出力先です。整数の演算、条件分岐、整数範囲のループ、関数の呼び出しに加えて、次の処理に対応します。

- `Int`・`Int128`・`Float`・`Char`・`Bool`・`Str` の入出力と、これらを要素とする多次元配列の入出力
- 構造体とタプルの構築、フィールドの読み書き、タプルの分解、`Vec` を介した再帰型
- `Option` と列挙型の構築・分解、ガード付きの `match`、`if let`、`let else`、`while let`、`for let`
- `try_read` による入力の有無の判定と `read_line` による行の読み込み
- 浮動小数点数の四則演算、累乗、比較、整数や文字列との変換
- 初期値のない変数の宣言と、代入前の読み出しの検査
- 右辺で配列が置き換わる場合を含む、添字付きの `<?=` と `>?=` による更新
- 通常の代入と引数渡しによるコピー、`ref` 引数からの更新、関数からの返却
- 長さの取得、負の添字を含む読み書き、連結、末尾への追加、辞書順比較、文字列や配列の `contains`
- 配列・範囲・ユーザー定義のイテレーターを使った `for` と、自然終了時の `else`

例えば次のプログラムでは、コピーした配列の内側だけを書き換えます。出力は `abc abX` です。

```rusk
let rows = [["abc"]];
let copy = rows;
copy[0][0][-1] = 'X';
wt rows[0][0], copy[0][0];
```

`--target crumb` と `--compact` は併用できません。`--backend` を省略した `rusk compile` と既定の LLVM IR 出力は従来の経路を使います。

## 整形と依存ファイル

`rusk fmt [OPTIONS] FILE...` は各ファイルの構文を解析し、字下げや空白を整えます。型検査や `include` 先の読み込みは行いません。

| コマンド | 動作 |
|---|---|
| `rusk fmt main.rusk` | 1 ファイルの整形結果を標準出力に表示。入力は変更しない |
| `rusk fmt --check main.rusk lib.rusk` | 整形が必要なファイルがあれば失敗。CI 向け |
| `rusk fmt --write main.rusk lib.rusk` | 全入力を解析してから、変更があるファイルを上書き |
| `rusk dependencies main.rusk` | 起点とそこから取り込むファイルを、絶対パスで 1 行に 1 件表示 |

整形器は 100 桁を目安に折り返し、整形後にも構文を解析して字句やコメントの対応が保たれているか調べます。長い文字列などは 100 桁を超えることがあります。解析に失敗すれば書き込みを始めません。書き込み時の置換はファイルごとに行うので、途中で I/O エラーが起きると更新済みのものは残ります。

複数ファイルを整形する場合は `--check` か `--write` の一方を選びます。両者は併用できません。`dependencies` は型検査を必要としないので、型エラーの修正中にも依存関係を調べられます。

## 宣言を探す・文書を生成する

`rusk search [OPTIONS] QUERY` は大文字・小文字を区別せずに名前・署名・説明を探します。名前の完全一致、前方一致、名前や署名の部分一致、説明の一致の順に表示します。`rusk doc [OPTIONS]` は Markdown の一覧を生成します。既定の対象は標準ライブラリの公開宣言です。

| オプション | 適用先と動作 |
|---|---|
| `--file FILE` | 両コマンドで指定ファイルと取り込み先を対象にする |
| `--stdlib` | `--file` と一緒に指定して標準ライブラリを加える |
| `--all` | 標準ライブラリ内部の宣言も表示。呼び出しやフィールド参照の権限は変わらない |
| `--json` | 両コマンドで機械可読な JSON を出力する |
| `--source-url URL` | `doc` の Markdown に標準ライブラリの定義へのリンクを追加。`--json` と併用不可 |

```sh
rusk search sum
rusk search 'Vec<Int>' --file main.rusk --stdlib --json
rusk doc --file main.rusk > project.md
rusk doc --json > api.json
```

JSON の `version` は出力形式の版です。`entries` の各要素に `id`、`signature`、`qualified_name`、`description`、定義位置 `file`・`line`・`column` などがあります。`doc` にはファイル単位の説明 `files` もあります。ブラウザからは [API リファレンス](library/api.md) の検索欄を使えます。

## ファイル名と終了ステータス

空白を含むパスは引用符で囲みます。`-` で始まるファイル名には `rusk compile -o main -- -sample.rusk` のように `--` を置きます。生成先には入力ファイルや取り込み先と異なるパスを使ってください。

通常の成功は終了コード 0、処理中のエラーは 1、引数やオプションの誤りは 2 です。診断は標準エラーに出ます。生成した実行ファイルの失敗については [エラーと制限事項](errors.md) を参照してください。
