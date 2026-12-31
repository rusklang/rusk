# Rusk 0.3.2 の検証と配布

Linux x86-64 向けに、標準ライブラリを組み込んだ単一の `rusk` を配布します。公開前の検証には `dev/0.3.2` ブランチを使用します。

## Crumb との組み合わせを検証する（0.3.2）

Rusk と Crumb は別々に配布します。Rusk のアーカイブには Crumb を同梱しません。`rusk compile --backend crumb` を使う場合は、別途展開した `crumb` を `PATH` に置くか、環境変数 `CRUMB` に実行ファイルのパスを指定してください。

次の例では、[Crumb の配布候補](https://rusklang.github.io/crumb/v0.1.0/cli/)を `../crumb-install/` に展開済みとします。

```sh
python3 tools/candidate.py --worktree --crumb ../crumb-install/crumb
```

通常の配布ビルドは Git の HEAD を使います。`--worktree` は未コミットの変更も含めてビルドし、ファイル名に `-dev` を付けます。リリース時はこのオプションを外してください。`--crumb` があると、アーカイブから取り出した Rusk と指定した Crumb を別々のディレクトリに置いて、標準入出力での変換、`PATH` と `CRUMB` の両方でのコンパイル、実行結果を確認します。

展開済みの実行ファイルだけを使って再検証することもできます。2 番目のコマンドは標準ライブラリの API 文書にある実行例を Crumb 経由でテストします。作業ディレクトリを切り替えるため、ここでは `CRUMB` に絶対パスを指定します。

```sh
python3 tests/installed_crumb.py ../rusk-install/rusk ../crumb-install/crumb
CRUMB="$PWD/../crumb-install/crumb" python3 tests/native_api.py ../rusk-install/rusk --backend crumb
```

## 候補を検証する

Linux x86-64 で Rust stable（rustfmt、Clippy、rust-docs を含む）、Python 3.12 以上、Git、GNU time、Clang、C++20 とサニタイザーが使える環境を用意します。

```sh
python3 -m pip install -r requirements-docs.txt
python3 tools/test.py --problems /path/to/library-checker-problems
python3 tests/verify.py matrix --jobs 4
python3 tools/operator_matrix.py --check 0.3.2
python3 tests/verify.py benchmark
python3 tests/benchmark_affine.py --problems /path/to/library-checker-problems --check --repeats 5
python3 tools/candidate.py
```

`tools/test.py` は以下の部分実行にも対応します。失敗した段階だけを再実行するときに使います。

| `--suite` | 検査対象 |
|---|---|
| `checks` | Rust と Rusk の整形、Clippy、公開 API の契約と文書の対応表 |
| `tests` | Cargo テスト、Python テスト、CLI・API、未使用の定義と具体化、全入出力例と短縮版 LLVM IR・C++20 |
| `local` | `checks` と `tests` |
| `sanitizers` | LLVM と C++ のメモリ・リーク検査、C++ の未定義動作検査 |
| `public` | 通常の LLVM IR・短縮版 LLVM IR・C++20 で Library Checker、AOJ、AtCoder の全対象 |
| `all`（既定） | 上記の全段階 |

生成済みの公式 checker と入力、ローカルの `~/procon-statements/aoj/problems`、同梱の `verification/atcoder.json` を使います。[検証対象](../verification/problems.tsv) は Library Checker 23 問 24 解答、AOJ 53 解答、AtCoder 132 問 388 サンプルです。リーク検査が動作しない環境では、対応する環境で再実行します。

`tests/verify.py matrix` はリリース前の追加検査です。全 870 本で、入力ファイルと自動生成分を合わせた 1,964 ケースを、LLVM IR・C++20、通常・短縮、`-O0`・`-O2` の 8 通りで実行します。期待する終了コード、標準出力、標準エラーを照合します。特定のグループだけなら、例えば `python3 tests/verify.py matrix --group index_timing --group index_observers` と指定できます。

短縮版は通常版とのバイト数と元ソースの JSON を比較し、生成したプログラムを実行します。LLVM IR は短縮時とリンク時に同じ `CLANG` を使用します。単独で実行する場合は以下のコマンドを使います。

```sh
python3 tests/verify.py compact --backend llvm
python3 tests/verify.py compact --backend cpp
python3 tests/judge_samples.py atcoder --backend llvm-compact
python3 tests/judge_samples.py aoj --backend llvm-compact
python3 tests/library_checker.py --problems /path/to/library-checker-problems --backend llvm-compact
```

### 並列実行と中断後の再開

通常の入出力例、短縮版、サニタイザーは既定で最大 4 並列です。メモリが少ない場合は `--jobs 1` にします。再開する場合は初回から次のように指定します。

```sh
python3 tools/test.py --suite tests --jobs 4 --resume
```

同じコマンドを再実行すると、32 分割した各検査のうち成功した区画だけを省略します。並列数は途中で変えられます。記録先は `target/verification/` です。処理系、外部コンパイラ、テスト、標準ライブラリなどの内容が変わると別の記録を使います。システムヘッダーや共有ライブラリを更新した場合は `--resume` を外して検証し直してください。Cargo テスト、CLI・API、公開問題は毎回実行します。

### 公開版との比較

比較基準は [v0.3.0](https://github.com/rusklang/rusk/releases/tag/v0.3.0) の Linux x86-64 版と、同じタグのソースです。リポジトリ直下で次の手順を実行します。

```sh
mkdir -p target/published-0.3.0
(
  cd target/published-0.3.0
  archive=rusk-0.3.0-x86_64-unknown-linux-gnu.tar.gz
  curl -fLO "https://github.com/rusklang/rusk/releases/download/v0.3.0/$archive"
  echo "296a33ca30abfeeb31e76f0245a95277cb6f097056c94eb6e6f0bfc1d96f4dba  $archive" | sha256sum -c - && tar xzf "$archive" rusk
)
cargo build --locked --release
python3 tests/compare_release.py --jobs 4 --report target/release-comparison.json
python3 tests/benchmark_compiler.py --repeats 5
python3 tests/benchmark_stages.py --repeats 7
python3 tests/benchmark_traits.py --repeats 7
python3 tests/verify.py benchmark --published
```

比較スクリプトはタグのコミットと実行ファイルの SHA-256 を検証します。公開 2,324 宣言の ID、ファイル、修飾名、シグネチャを照合します。コンパイルエラー 66 例は位置とメッセージを比較し、フィールド初期化で実際の型が加わる診断は新旧それぞれの文面を検査します。旧版の 862 本について、各版のソースから LLVM IR と C++20 の通常版・短縮版を生成し、埋め込みソース、終了コード、標準出力、標準エラーを照合します。仕様変更による出力差分は理由と一緒に `compatibility/0.3.0/outputs.json` に記録します。

0.1.1 との互換性を調べるには、タグ `v0.1.1` の作業ツリーを別に用意して `python3 tools/test.py --suite reference --reference /path/to/rusk-0.1.1` を実行します。0.2.4 の公開 691 宣言の移行先は [文書の対応表](coverage.md) で引き続き検査します。

## ベンチマークの読み方

[0.3.1 候補の性能記録](../releases/0.3.1-performance.md) に比較条件と測定値を掲載しています。

`python3 tests/benchmark_compiler.py --repeats 5` は 100・1,000・3,000 個の関数を定義して各関数を 1 回呼び出すソースを生成します。両版を交互に実行し、LLVM IR への `transpile` 単体と Clang によるリンクを含む `compile -O2` の時間とピーク RSS を別々に測ります。生成したプログラムの出力も毎回検査します。`--functions 500 2000` のように規模を指定できます。各規模で両版を1回ずつ予熱し、外部コマンドの起動から終了までの経過時間を記録します。`--version` の起動時間は各21回です。各試行の値、実行ファイルのサイズと処理系の SHA-256 は `target/compiler-times.json` に残ります。

`python3 tests/benchmark_stages.py --repeats 7` は v0.3.0 のソースを Git から一時展開し、両版に同じテスト専用の計測コードを組み込んで Cargo の release 設定でビルドします。両版の依存パッケージを事前に取得してください。ソース長と呼び出し数（256回）を固定し、定数引数の種類を 1・16・64・256 に変え、各回で HIR の関数数を検査します。区間アフィン変換は各版の API に対応するソースで測ります。予熱後、両版の順を交互に変えて毎回新しいプロセスで実行します。入力をメモリに読み込んだ後の標準ライブラリを含む構文解析と AST 生成、HIR、LIR、検証、最適化、LLVM IR と C++ の順でのコード生成を区切り、ナノ秒単位の結果を `target/stages.json` に記録します。両スクリプトとも `--report` で保存先を指定できます。

`python3 tests/benchmark_traits.py --repeats 7` は、トレイト制約を持つ関数を 256 回呼び出し、レコード型の定数引数を変えて 1・16・64・256 通りの具体化を検査します。さらに通常関数 3,000 個、未使用の制約付きジェネリック関数 6,000 個、区間アフィン変換も計測します。未使用の例では 6,000 個の定義を検査し、具体化する関数が 0 個であることを確認します。`target/traits.json` に両版のトレイト登録、シグネチャ登録、制約の証明、引数推論、関数本体の変換などに要した時間（ナノ秒）、呼び出し回数、ヒープ確保回数、要求バイト数を記録します。0.3.1 では定義時検査、具体化、型の共有、名前の探索とスコープの確保を分け、標準ライブラリの読み込み時間や型・証明の再利用も記録します。内側の処理に費やした時間と確保は外側の値から除外します。再確保では要求した新しいサイズ全体を加算します。プロセス全体のピーク RSS（KiB）は別に記録します。計測用の `profile-hir` 機能はテストビルドだけで有効です。計測自体の負荷があるため、公開版との時間比較には通常ビルドを使います。

`python3 tests/verify.py benchmark` は静的区間和、二分探索、格子 BFS、Union-Find、ABC177 E、永続データ構造に加え、区間の関数合成、最短路、永続 Union-Find、畳み込み、構造体のコピー、イテレータとクロージャの計 12 種類の入力と正答を生成します。

- LLVM は `-O0` と `-O2`、提出用 C++20 は `-O2` で測ります。
- 実行順の先頭をずらしながら各条件を 6 回試し、全回の出力を検査します。初回を除く 5 回の実行時間と最大常駐メモリの中央値を表示します。実行時間には最小値と最大値を併記します。コンパイル時間は実行時間に含めず、外部コンパイラを含むビルド時間（各条件 1 回）と実行ファイルのバイト数を別に表示します。
- `python3 tests/verify.py benchmark --published` は公開版 0.3.0 のソースと実行ファイルで同じ入力と正答を使い、LLVM と C++20 の `-O2` を比較します。同じソースを別の処理系で測るには `--baseline /path/to/rusk` を使います。
- 記録には入力規模、リビジョン、CPU、Clang と C++ コンパイラの版も添えます。異なるマシンの数値を直接比べず、同じ環境で再測定してください。

`python3 tests/benchmark_affine.py --check --repeats 5` は Library Checker の `range_affine_range_sum` の最大ランダム入力（N = Q = 500,000、seed 0〜2）を生成し、公式解と全出力を照合します。LLVM と C++20 の各 `-O2` について、入力ごとに実時間の中央値が 3 秒以内、全試行のピーク RSS が 80 MiB 以内かを調べます。確保回数は各入力で初期化のみと先頭 1,000 クエリを追加した場合を別プロセスで比較し、差が 0 か確認します。キャッシュの場所は `--problems`、比較する処理系は `--rusk` で変更できます。

## 文書を公開前に検証する

単独のサイトは次の手順で作ります。コンパイラや同梱 API を変更した場合は `RUSK` に指定するバイナリも再ビルドします。文法変更時は `python3 tools/grammar_reference.py --write` で [文法一覧](grammar.md) を更新します。

```sh
cargo build --release --locked
RUSK=target/release/rusk python3 -m mkdocs build --strict
python3 tools/check_docs_links.py target/site
python3 tools/documentation_inventory.py
RUSK=target/release/rusk python3 -m unittest discover -s tests -p 'test_*.py'
python3 tests/native_api.py target/release/rusk
```

`tools/build_versioned_docs.py` は各タグのコードとビルドフックを実行するため、`--history` には信頼できる公式の履歴を指定してください。各版の API はその版の処理系から生成します。リリース前は次のように作業ツリーを開発版と次の正式版候補の両方に使えます。正式タグの作成もリモートへの書き込みも行いません。

```sh
RUSK="$PWD/target/release/rusk" python3 tools/build_versioned_docs.py --history . --preview-version v0.3.2
python3 tools/check_docs_links.py target/docs-preview
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/docs-preview
```

ブラウザで `http://127.0.0.1:8000/` を開き、最新版への転送、版の選択、各版のトップと API を確認します。自動確認には Node.js、`puppeteer-core` と Chromium を用意し、`CHROME_BIN=/path/to/chromium node tests/docs_browser.cjs target/docs-preview` を実行します。テストは一時的にループバックアドレス上で配信し、公開時と同じ `/rusk/` 以下で版の切り替えと検索を検査します。

正式タグを含む履歴では `--preview-version` を外します。公開用の `target/docs-site` では最新の安定タグを既定にし、開発中の内容は `dev` に置きます。`target/docs-preview` は Pages ワークフローの公開対象に含めません。

## 配布物を試す

作業ツリーの変更をコミットし、検証した HEAD と `candidate.json` のリビジョンが一致することを確認します。配布候補はコミットから新規にビルドされます。`archive` には今回生成されたファイルのベース名を指定します。

配布候補と正式版の CI は Ubuntu 22.04 の x86-64 環境でビルドします。新しい環境で作った実行ファイルは、同じターゲット名でもより新しい glibc が必要な場合があります。ローカルで作った候補を配布用に評価するときは、展開した実行ファイルの依存バージョンを `readelf --version-info` で調べ、Ubuntu 22.04 でも起動とコンパイルを確認してください。

```sh
archive=rusk-0.3.2-x86_64-unknown-linux-gnu.tar.gz
(cd target/candidates && sha256sum --check "$archive.sha256")
file="$PWD/target/candidates/$archive"
dest=$(mktemp -d)
tar -xzf "$file" -C "$dest"
"$dest/rusk" --version
```

配布物にはコンパイラの版・リビジョン・SHA-256 を記録した `candidate.json`、ライセンス本文、依存ライブラリの通知を含めます。作成時には展開した実行ファイルで CLI、整形、API、未使用の定義と具体化の診断、導入例、LLVM と C++20 の出力、提出コード内のソース情報を確認します。

## 公開時の手順

以下は候補を検証した後、別途公開を承認したときの作業です。

1. `dev/0.3.2` のプルリクエストで Actions と配布物を確認し、検証済みの変更を main に取り込みます。Cargo.toml、Cargo.lock、版表示、導入例、ソース URL、ライセンスを確認します。
2. 公開の承認後に検証済みのコミットへ注釈付きタグ `v0.3.2` を付けます。[リリースノート](../releases/0.3.2.md) をタグの注釈に使います。
3. タグを push すると Release ワークフローが版を照合し、再ビルドと展開検査を通過したアーカイブと SHA-256 を GitHub Releases へ公開します。
4. 版別ドキュメントの再生成後、`latest` と導入例が配布版に一致し、旧版の URL も開けることを確認します。問題があれば旧版を案内し、公開タグを変更せず修正版を別の版として検証します。
