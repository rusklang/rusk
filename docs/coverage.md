# 文書と実装の対応

この章は機能を追加したとき、更新すべきページと検証例を探すための案内です。利用者向けの仕様は [型推論・スコープ・寿命](semantics.md)、[文法](grammar.md)、[演算子](operators.md)、[API リファレンス](library/api.md) から参照できます。

## 0.1.1 の文書から探す

旧版は `053343c923d511be2cb94cc07d18a0c5c71cb151` に固定しています。ヘッダーのバージョン選択で `v0.1.1` に切り替えると、旧版の本文と当時の API 一覧を確認できます。

| 旧版の内容 | 0.3.2 の対応先 |
|---|---|
| 導入・チュートリアル・コマンド・整形 | [インストール](index.md)、[区間和の演習](tutorial.md)、[CLI](cli.md) |
| 共有・再束縛・アクセス制限・脱出解析 | [値の規則](semantics.md)、[関数とコピー](functions.md)、[旧契約の移行](migration-0.2.md) |
| 文法・式・最小最大・演算子 | [EBNF](grammar.md)、[演算子](operators.md)、[変数と演算](language.md) |
| 列挙型・パターン・ループ・ブロック | [型](types.md)、[パターン](patterns.md)、[分岐と反復](control-flow.md) |
| 型・レコード・独自ライブラリ | [型とデータの構築](types.md)、[ファイル分割](modules.md)、[拡張](extending.md) |
| 列・辞書・データ構造・アルゴリズム | [コレクション](collections.md)、[アルゴリズム](algorithms.md)、[実践例](practice.md) |
| 読み取りと表示 | [入出力と文字列](io.md)、[エラー](errors.md) |
| C++ extern・共有 ABI | [移行手順](migration-0.2.md)。旧 ABI の詳細は v0.1.1 に保存 |
| 設計・中間表現・文書コメント・拡張方法 | [コンパイラ](compiler.md)、[標準ライブラリと文書](extending.md) |
| 検証・性能・配布 | [検証と配布](release-candidate.md) |
| 開発途中の計画・β版の測定記録 | 当時の記録として v0.1.1 に保存。現行の仕様や性能保証には含めない |

## 台帳を生成する

リポジトリのルートで実行します。同梱の移行記録と現行の実装を照合します。さらに元の文書の行番号を検査する場合だけ、固定コミットを含む Git 作業ツリーを `--history` で指定します。

```sh
cargo build --release --locked
python3 tools/documentation_inventory.py --rusk target/release/rusk
```

`target/documentation-inventory.json` に以下の対応が出ます。件数は開発版の文書整備時点の値です。`pages` のファイル名と `sections` の出典は旧版、対応先のページ名は現行版を指します。

| キー | 照合内容 |
|---|---|
| `pages` | 旧版の Markdown 69 ページ、README、生成 API の計 71 項目。歴史資料には `historical` を付ける |
| `sections` | 旧版の仕様・運用上の主要見出し 267 件。元ファイルの行、移行判定、根拠となるテスト、現行のページを記録 |
| `legacy_api` | 旧宣言 1,193 件。公開 683 件と内部 510 件を分け、旧署名、検証結果、同じ修飾名の現行候補を記録 |
| `migration_api` | 0.2.4 の公開 691 宣言。変更後の API と非公開化した項目は [移行ガイド](migration-0.3.md) を参照 |
| `public_api` | 現行の公開宣言 2,324 件。宣言 ID、署名、ファイル、生成ページのアンカーを対応付ける |
| `grammar`・`operators` | 文法 270 規則と旧版の演算子・構文 47 項目。旧記法の廃止も追跡する |
| `commands` | 主コマンドとサブコマンドのヘルプから取得したオプション |
| `compiler`・`library` | `src/` の実装ファイルと `lib/` の宣言元。明示的な取り込み専用の 7 ファイルは [補助ライブラリ](modules.md) を参照 |
| `tests` | 回帰テスト 862 グループ。既存の検証記録と現行版固有の例から対応する章を引く |

`same_name` は検索候補です。オーバーロードの統合や `ref` の追加があるため、互換性を判断するときは `status`、`note`、`tests` も確認してください。動的配列とそのイテレーターを統合したため、廃止された名前は [移行ガイド](migration-0.2.md) を参照してください。`Slice.version` はスライスが所有元をコピーするようになったため現行の宣言にはありません。

旧公開宣言は同等 243 件と移行対応 440 件です。移行対応には書き換えて使うものと、旧処理系を明示して使うものが含まれます。変更内容は [移行ガイド](migration-0.2.md) と `compatibility/0.1.1/evidence.json` を参照してください。

## 完了を確認する検査

対応先の存在を調べるだけでは、例の挙動や計算量の正しさは判定できません。実装を変更したときは次の組合せで確認します。

1. `python3 tools/test.py --suite local` で現行の実装とテストを照合します。
2. `tests/test_documentation.py` で掲載例とエラー位置を検査し、`tests/native_api.py` で各署名の説明・前提条件・計算量・実行例を検査します。実行例は LLVM と C++20 の双方で出力を照合します。
3. `tools/documentation_inventory.py` で出典行や未登録の回帰グループを確認します。計算量と前提条件は該当する実装のループ、再帰、データ構造、境界検査と照合します。
4. [公開前の手順](release-candidate.md) に従い、生成サイトの内部リンク、ソース位置、API 検索、バージョン切り替えを確認します。

## 構文と演算子を調べる

```sh
cargo test --locked grammar_coverage -- --ignored --nocapture
cargo build --locked --release
python3 tools/operator_matrix.py --jobs 4 --check 0.3.2
```

最初のコマンドは Parol が選んだ生成規則ごとに、対応するファイルを `target/language-coverage.json` に書きます。対象は `tests/cases`、`tests/compile_errors`、`examples`、`verification`、`lib` の Rusk ソースです。旧版の `v0.1` は除きます。省略・反復を展開した後の規則を数えるため、文法台帳の件数とは異なります。0.3.1 では非終端記号405個、生成規則636個をすべて通ります。CI と `tools/test.py --suite tests` は未検証の生成規則が1件でもあれば失敗します。空の列挙型や位置引数に既定値を指定したメソッドは、構文解析が成功したあとに拒否する例です。

最後のコマンドは引数の型を明示して、単項演算5種と二項演算40種の成否と診断を `target/operator-matrix.tsv` に記録します。基本型、タプル、配列、範囲など20種の型を組み合わせた16,100件です。型名の解決に失敗した場合は集計前に停止します。`--check 0.3.2` は型ごとの規則を記した `tools/operator_contract.py` と照合し、受理する365件と拒否する15,735件のどれか一つでも異なれば失敗します。

0.3.0、0.3.1、0.3.2 の組み合わせと成否は同じです。0.3.0 の実行ファイルを照合するときは `--check 0.3.0` に切り替えます。

0.2.4 の検査には `--common --check 0.2.4` を指定し、`--rusk` と `--output` で処理系と保存先を分けます。対象は `Int`、`Int128`、`Float`、`Bool`、`Char`、`Str`、`Vec<Int>`、`Option<Int>` の8型で、閉区間 `..=` を除く2,536件です。0.2.4 で受理した267件はすべて0.3.1でも使え、さらに `Option<Int>` 同士の順序比較と最小・最大の9件を受理します。リテラルの型推論、ユーザー定義演算、実行時の値や評価順序はこの集計の対象外です。

## 実行時の診断とバックエンドの差分

`python3 tools/test.py --suite local` と CI は次の検査も実行します。単独で実行する場合はリリース用バイナリを先にビルドします。

```sh
python3 tests/runtime_errors.py
python3 tests/differential.py --seed 0 --count 128 --jobs 4
```

`runtime_errors.py` は LIR のエラー種別と標準ライブラリの `__require__` のメッセージを、回帰テストの `.err` と照合します。結果は `target/runtime-errors.tsv` に出ます。同じメッセージを出す複数の経路は区別できません。配列と文字列の確保失敗は Linux x86-64 のリンカーの `--wrap` で生成プログラム内の確保だけを失敗させ、正常時の出力と失敗時の終了コード・位置・文面を確認します。

`differential.py` はシードごとに、配列のコピーと参照渡し、クロージャのキャプチャ、ジェネリクス、整数演算、右辺の評価で内側の配列が伸びる負の添字への複合代入を組み合わせたプログラムを生成します。LLVM と C++ の各 `-O0`・`-O2` で標準出力・標準エラー出力・終了コードを Python の計算結果と照合します。通常は 16 本です。失敗した場合は `target/differential/シード値/` にソースと入力を保存します。`--seed シード値 --count 1` で再実行できます。

## 標準型のトレイトを検査する

`python3 tools/api_contracts.py` は公開宣言から各型の実装を集め、`target/api-contracts.json` の `sequence_contracts` に型別の要求一覧を書き出します。自由関数 `len` を持つ標準型には `HasLen`、標準の `Sequence` には `IntoIterator` を要求します。通常版と永続版で更新方法を区別し、読み取り専用スライスへの更新操作の追加も検出します。独自型にはこの標準ライブラリの規約は適用しません。

## 標準ライブラリを比較する

`python3 tools/library_comparison.py` は競技プログラミングで使う機能の対応表を `target/library-comparison.tsv` に出力します。比較対象は [ACL](https://atcoder.github.io/ac-library/production/document_ja/index.html)、[Rust の整数](https://doc.rust-lang.org/std/primitive.i64.html)と[スライス](https://doc.rust-lang.org/std/primitive.slice.html)、[C++ のアルゴリズム](https://en.cppreference.com/w/cpp/algorithm.html)と[ビット幅](https://en.cppreference.com/w/cpp/numeric/bit_width.html)から選びました。

「対応」は同じ目的の操作がある場合、「一部」は対象の型や操作に制限がある場合、「代替」は既存の操作を組み合わせる場合、「未提供」は専用の公開 API が見当たらない場合です。分類は手作業で行い、スクリプトでは公開名の有無の変化を検出します。計算量や個別の境界条件はそれぞれの仕様を確認してください。
