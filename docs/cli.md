# コマンドライン

`rusk --version`（`-V`）で実行中の版を調べます。0.2.4 の構文は `rusk コマンド オプション 引数` です。`rusk help`、`rusk -h`、`rusk --help` は一覧、`rusk help compile` と `rusk compile --help` は個別の説明を表示します。各コマンドにも `-h` と `--help` があります。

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
