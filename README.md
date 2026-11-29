# Rusk

Ruskは競技プログラミング向けの言語です。Rustで実装した処理系がRuskのソースを単一のC++20ソースへ変換します。作者自身の書きやすさと、競技プログラミングで十分な実行速度を目指しています。Rusk の処理系と標準ライブラリをこのリポジトリで開発しています。現在の仕様と制限は文書に、これから取り組む範囲は[作業計画](docs/development/plan.md)に記載しています。

## 試す

Linux x86-64用のバイナリは[GitHub Releases](https://github.com/rusklang/rusk/releases)から入手できます。[導入と実行](docs/getting-started/index.md)に版を指定してインストールする手順があります。

ソースから試す場合はRust stableと、`__int128`に対応したGCCまたはClangのC++20環境を用意します。

```bash
cargo run --locked -- compile examples/aplusb.rusk -o /tmp/aplusb.cpp
g++ -std=c++20 -O2 /tmp/aplusb.cpp -o /tmp/aplusb
printf '10 32\n' | /tmp/aplusb
```

出力は`42`です。インストールと提出用C++の生成は[導入と実行](docs/getting-started/index.md)を参照してください。

```rusk
in n: Int;
in a(n): Vec<Int>;
let total := 0;
for x in a { total += x; }
wt total;
```

入力が`4`と`3 1 4 2`なら、出力は`10`です。トップレベルに実行文を書きます。

[実行例の一覧](examples/README.md)から次に試すプログラムを選べます。

## 現在使えるもの

検査付き64・128ビット整数、64ビット浮動小数点、ASCII文字列、配列、タプル、構造体、enumとOption、パターン分岐、ブロック式、ループ、再帰・オーバーロード・型引数付き関数、捕捉付き無名関数が使えます。名前付き関数とstruct・enumはブロック内にも定義でき、ローカル関数の捕捉や、オーバーロード集合・ジェネリック関数の受け渡しにも対応します。

`let b := a;`はオブジェクトを共有し、`let b = a;`はコピーします。既存の変数に対する`=`は中身を更新し、`:=`は共有先を結び直します。整数にも同じ規則を適用します。`readonly`・`fixed`・`noescape`で利用を制限し、推論した共有・効果・脱出の情報に照らして契約を検査できます。

標準ライブラリは辞書・集合、遅延map/filter、集計・探索・ソートを備えます。追加のデータ構造にはUnion-Find、Fenwick Tree、セグメント木、優先度付きキューがあります。標準の操作はRusk関数またはC++へ接続する通常のextern宣言で記述し、型・関数の具体化と参照解決を共通の基盤で扱います。遅延・永続セグメント木、巻き戻しUnion-Find、グラフ・文字列・数論のアルゴリズムも利用できます。

再帰型と循環共有に対応します。循環を切る責任は利用者が持ちます。Int・Boolのコンパイル時の値引数と`readonly T`の型表記を扱えます。任意精度整数BigInt、直接格納するIntArray、ビット列、固定長配列、スライス、整列コンテナ、順列列挙も標準で使えます。関数には名前付き専用引数と既定値を指定できます。一般のコンパイル時関数評価は未実装です。対応範囲は[機能と制限](docs/reference/status.md)、今後の方向性と未決定事項は[将来の方針](docs/future.md)を参照してください。

## ドキュメント

- [公開サイト](https://rusklang.github.io/rusk/)／[ドキュメントの入口](docs/index.md)
- [チュートリアル](docs/getting-started/tutorial.md)／[型の一覧](docs/reference/types.md)／[演算子](docs/reference/operators.md)／[言語リファレンス](docs/reference/index.md)／[標準ライブラリ](docs/library/index.md)
- [ソースの整形](docs/getting-started/formatting.md)／[文書コメント](docs/development/doc-comments.md)
- [開発ガイド](docs/development/index.md)／[変換パイプライン](docs/development/pipeline.md)／[externの規則](docs/development/extern.md)
- [設計方針と今後の課題](design/README.md)／[過去の開発記録](docs/development/history.md)

利用者向けのページは現行の処理系を説明します。未実装の方針と候補は設計ノートに分け、版ごとの作業経緯・測定結果は開発記録に保存します。

## 実例と検証

[AtCoderの113問](verification/atcoder/README.md)は保存済み公式サンプル334件と照合します。[AOJの53解答](verification/aoj/README.md)と[Library Checkerの18解答](verification/library_checker/README.md)は公開ケースで検証します。これらはローカル検証で、オンライン提出のAC確認を意味しません。

```bash
python3 tools/test.py --suite local
python3 tools/test.py
```

後者はサニタイザーと公開問題の検証も含みます。依存ツール、対象の絞り方、文書例・examplesの検証範囲は[テストの実行](docs/development/verification.md)を参照してください。

文書サイトはMkDocs Materialで生成します。[編集と公開](docs/development/documentation.md)に準備とstrictビルドの手順があります。

## ライセンス

Rusk 本体は [MIT](LICENSE) です。生成 C++ に組み込まれる Rusk 提供コードは [MIT-0](LICENSE-MIT-0) でも利用できます。
