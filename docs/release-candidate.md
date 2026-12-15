# Rusk 0.2.0 の検証と配布

配布物には `rusk 0.2.0` と互換モード用の `rusk 0.1.1` を同梱します。公開前の検証には `release/0.2.0` ブランチを使用します。

## 候補を検証する

Linux x86-64 で Rust stable（rustfmt、Clippy、rust-docs を含む）、Python 3.12 以上、Git、Clang、C++20 とサニタイザーが使える環境を用意します。`old` は `053343c923d511be2cb94cc07d18a0c5c71cb151` に固定した旧版です。版別プレビューには過去の全リリースタグを含む履歴を使います。

```sh
old=target/rusk-c-reference
git worktree add --detach "$old" v0.1.1
python3 -m pip install -r requirements-docs.txt -r "$old/requirements-docs.txt"
python3 tools/test.py --reference "$old" --problems /path/to/library-checker-problems
python3 tests/verify.py benchmark --reference "$old"
python3 tools/build_versioned_docs.py --history . --preview-version v0.2.0
python3 tools/candidate.py "$old"
```

`tools/test.py` は以下の部分実行にも対応します。失敗した段階だけを再実行するときに使います。

| `--suite` | 検査対象 |
|---|---|
| `checks` | Rust と Rusk の整形、Clippy |
| `tests` | Cargo テスト、Python テスト、CLI・API、全入出力例と短縮版 C++20 |
| `reference` | 旧版の台帳の完了と旧版・0.2.0 の実行比較 |
| `local` | 上記の3段階 |
| `sanitizers` | LLVM と C++ のメモリ・リーク検査、C++ の未定義動作検査 |
| `public` | LLVM と C++ で Library Checker、AOJ、AtCoder の全対象 |
| `all`（既定） | 上記の全段階 |

生成済みの公式 checker と入力、ローカルの `~/procon-statements/aoj/problems`、固定版の AtCoder サンプルを使います。検証時は `--allow-missing` を付けません。Library Checker は 17 問 18 解答、AOJ は 53 解答、AtCoder は 128 問 377 サンプルが対象です。旧版の仕様に依存するプログラムは [移行ガイド](migration-0.2.md) で経路を確認します。サニタイザーでリーク検査が動作しない環境では、対応する環境で再実行します。

## ベンチマークの読み方

`python3 tests/verify.py benchmark --reference "$old"` は静的区間和、二分探索、格子 BFS、Union-Find、ABC177 E、永続データ構造の 6 種類の入力と正答を生成します。旧版はあらかじめ `cargo build --release --locked` でビルドしておきます。

- 0.2.0 の LLVM は `-O0` と `-O2` の両方を測ります。参照先を指定すると、0.2.0 と 0.1.1 から生成した C++20 をそれぞれ `-O2` でビルドして比較します。
- 実行順の先頭をずらしながら各条件を 6 回試し、全回の出力を検査します。初回を除く 5 回の実行時間と最大常駐メモリの中央値が表示されます。コンパイル時間は含みません。
- 記録には入力規模、リビジョン、CPU、Clang と C++ コンパイラの版も添えます。異なるマシンの数値を直接比べず、同じ環境で再測定してください。

## 文書を公開前に検証する

単独のサイトは次の手順で作ります。コンパイラや同梱 API を変更した場合は `RUSK` に指定するバイナリも再ビルドします。文法変更時は `python3 tools/grammar_reference.py --write` で [文法一覧](grammar.md) を更新します。

```sh
cargo build --release --locked
RUSK=target/release/rusk python3 -m mkdocs build --strict
python3 tools/check_docs_links.py target/site
python3 tools/documentation_inventory.py --history .
RUSK=target/release/rusk python3 -m unittest discover -s tests -p 'test_*.py'
python3 tests/native_api.py target/release/rusk
```

`tools/build_versioned_docs.py` は各タグのコードとビルドフックを実行するため、`--history` には信頼できる公式の履歴を指定してください。各版の API はその版の処理系から生成します。リリース前は次のように作業ツリーを開発版と次の正式版候補の両方に使えます。正式タグの作成もリモートへの書き込みも行いません。

```sh
RUSK="$PWD/target/release/rusk" python3 tools/build_versioned_docs.py --history . --preview-version v0.2.0
python3 tools/check_docs_links.py target/docs-preview
python3 -m http.server 8000 --bind 127.0.0.1 --directory target/docs-preview
```

ブラウザで `http://127.0.0.1:8000/` を開き、最新版への転送、版の選択、各版のトップと API を確認します。自動確認には Node.js、`puppeteer-core` と Chromium を用意し、`CHROME_BIN=/path/to/chromium node tests/docs_browser.cjs target/docs-preview` を実行します。テストは一時的にループバックアドレス上で配信し、公開時と同じ `/rusk/` 以下で版の切り替えと検索を検査します。

正式タグを含む履歴では `--preview-version` を外します。公開用の `target/docs-site` では最新の安定タグを既定にし、開発中の内容は `dev` に置きます。`target/docs-preview` は Pages ワークフローの公開対象に含めません。

## 配布物を試す

作業ツリーの変更をコミットし、検証した HEAD と `candidate.json` のリビジョンが一致することを確認します。配布候補はコミットから新規にビルドされます。`archive` には今回生成されたファイルのベース名を指定します。

```sh
archive=rusk-0.2.0-x86_64-unknown-linux-gnu.tar.gz
(cd target/candidates && sha256sum --check "$archive.sha256")
file="$PWD/target/candidates/$archive"
python3 tests/legacy_package.py "$old" "$file" --match-pinned-baseline
python3 tests/legacy_sanitizers.py "$old" "$file"
dest=$(mktemp -d)
tar -xzf "$file" -C "$dest"
"$dest/rusk" --version
"$dest/rusk" --compat=0.1 --version
```

旧テストで固定版自体が失敗する場合は、同じテストを旧版で再現し、記録済みの失敗集合と照合します。新規の失敗、欠落したケース、未検証の項目は切り替え前に解消します。アーカイブには両バイナリ、マニフェスト、LICENSE、LICENSE-MIT-0、第三者ライセンスを含めます。インストール先では `rusk` と `rusk-0.1` を同じディレクトリに置いてください。

## 公開時の手順

1. `release/0.2.0` の Actions で配布物を確認し、検証済みの変更を main に取り込みます。Cargo.toml、Cargo.lock、版表示、導入例、ソース URL、ライセンスを確認します。
2. 公開の承認後に検証済みのコミットへ注釈付きタグ `v0.2.0` を付けます。タグの注釈がリリースノートになります。
3. タグを push すると Release ワークフローが版を照合し、再ビルドと展開検査を通過したアーカイブと SHA-256 を GitHub Releases へ公開します。
4. 版別ドキュメントの再生成後、`latest` と導入例が配布版に一致し、旧版の URL も開けることを確認します。問題があれば旧版を案内し、公開タグを変更せず修正版を別の版として検証します。
