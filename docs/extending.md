# 標準ライブラリと文書を拡張する

## まず利用者のコードとして試す

配列の中で指定値以上の要素を数える関数を追加する例です。`count.rusk` として保存します。

```rusk
//! 整数列の条件付き集計です。

/// threshold 以上の要素数を返します。
fn count_at_least(values: Vec<Int>, threshold: Int) -> Int {
    let count = 0;
    for x in values {
        if x >= threshold { count += 1; }
    }
    return count;
}

wt [1, 3, 3, 5].count_at_least(3);
```

`rusk compile count.rusk -o count`、`./count` の順に実行すると `3` が出力されます。`rusk doc --file count.rusk` でファイル説明と関数の説明を確認できます。`rusk search count_at_least --file count.rusk --json` は宣言の位置と署名も返します。

関数だけを別ファイルに置いて `include "count.rusk";` から使う場合は、例の最後の `wt` を呼び出し側に移します。取り込み先に実行文があると、読み込んだプログラムの一部として実行されます。標準ライブラリに登録するファイルには関数と型の宣言を置きます。

### コメントの結び付け

- 最初のコードより前に、独立した行の `//!` でファイル全体を説明します。
- `///` を宣言の直前に並べます。型、関数、フィールド、バリアントを説明できます。説明の中で段落を分けるには `///` だけの行を使います。
- 通常の空行や別のコメントで区切ると、後続の宣言に説明が付きません。コードの右に書いたコメントも宣言の説明にはなりません。

`src/api/catalog/comments.rs` が行と列を使ってコメントを宣言名に結び付け、`src/api/catalog/walk.rs` が宣言とスコープを収集します。`doc --file` は実行時に通る分岐に関係なく宣言を調べるため、コンパイル試験も別に行ってください。

## 同梱する

1. 既存の集計に加えるなら `lib/algorithms/aggregate.rusk` に関数と `///` を置きます。新規ファイルの場合は `src/compiler/stdlib/modules.rs` の `MODULES` に `module!("algorithms/count.rusk")` のように登録します。パスは `lib/` からの相対パスです。
2. 同名の候補を `rusk search count_at_least --all` で確認します。要素を変更しない例では `Vec<Int>` を通常の引数にします。呼び出し元への変更を仕様に含めるときだけ仮引数に `ref` を付けます。
3. `cargo build --release --locked` で再ビルドします。`include_str!` で同梱するため、インストール先で `lib/` を別途探す必要はありません。
4. `target/release/rusk doc --json` で署名を取得して次の API ガイドを記入します。再ビルド後、引数の型・戻り値・説明・定義行を確認します。署名変更では古いガイドのキーも同時に変更してください。

### 公開範囲と処理系の境界

| 設定 | 用途 |
|---|---|
| `module!` のパスに続ける関数名 | ライブラリ内部の補助関数を `private` に登録する |
| `opaque` | 表の節やイテレーターなど、利用者が内部のフィールドを直接触れない型 |
| `immutable` | 構築後に更新しない節。フィールドの参照も宣言ファイルの中に限る |
| `intrinsics` | 処理系が特別に扱う操作。通常の関数追加には不要 |

`src/compiler/stdlib/tuples.rs` は必要なタプルに対応する宣言を扱います。`lib/core/builtins.rusk-api` は型変換など、処理系側で実現する操作の**文書用の署名**です。ここだけに関数を書いてもコンパイル時の処理は増えません。新しい組み込み操作は [コンパイラの各段階](compiler.md) で型検査、LIR への変換、両生成器での処理を確認します。Rusk の既存操作だけで書ければ、新しい命令は不要です。

## 前提条件・計算量・実行例を登録する

`lib/api-guide.json` はオブジェクトの配列です。先ほどの関数なら次の 1 件を追加します。初めのテストプログラムから関数定義を除き、同梱された宣言を使う形にしています。

```json
{
  "signatures": ["fn count_at_least(values: Vec<Int>, threshold: Int) -> Int"],
  "requires": "空の入力も扱えます。しきい値と等しい要素も数えます。",
  "cost": "要素数 n に対して O(n) 時間、補助領域 O(1)。",
  "example": ["wt [1, 3, 3, 5].count_at_least(3);"],
  "output": ["3"]
}
```

`signatures` は宣言の完全な署名を使います。フィールドとバリアントには `owner` と `::` を先頭に付けます。複数の宣言を同じ例で説明するときは各オーバーロードの呼び出しや型の使い方が分かる例を用意してください。`example`、必要な場合の `input`、`output` は 1 行を 1 要素とする文字列の配列です。出力の末尾の改行は検証側で補います。

`src/api/guide.rs` がシグネチャで照合します。存在しない宣言や重複は生成時に失敗します。`tests/native_api.py` が公開宣言の掲載漏れを検出し、ソース・入力・期待出力の組ごとに実行します。内部宣言は `--all` で調べられます。例えば `PersistentFoldableArrayNode` の `value` と `children` は外部からアクセスできないので、通常の API 一覧からは除いています。

## 回帰テストを追加する

`tests/cases/count_at_least/` の下に `main.rusk` を一つ置きます。標準入力から配列としきい値を読む場合は、空列、しきい値と等しい値、負数、全件が該当する場合を別々に試します。

| ファイル | 役割 |
|---|---|
| `empty.in`、`mixed.in` | 入力ごとに名前を付ける。入力が空なら省略できる |
| `empty.out`、`mixed.out` | 同名の標準出力。出力がなくても空ファイルを置く |
| `bad.err` | 実行時エラーを期待するケースの標準エラー。終了コードは 1。`bad.out` に失敗までの出力を置く |

実行時に失敗するケースもコンパイルは成功する必要があります。型違いや構文エラーは `src/compiler.rs` などの失敗テストで診断を検査します。利用者向けの例は `docs/` と `tests/test_documentation.py` の `CASES` を対応させます。意図して失敗するガイドの例は [エラーと制限事項](errors.md) に置き、診断も照合します。

```sh
cargo build --release --locked
python3 tools/check_format.py --rusk target/release/rusk
python3 tests/native_api.py target/release/rusk
RUSK=target/release/rusk bash tests/run.sh
RUSK=target/release/rusk python3 -m unittest discover -s tests -p 'test_*.py'
```

`tests/run.sh --shard 1/4` のように 1 始まりで分割できます。全件を検査するにはすべての分割を走らせます。ベンチマーク、サニタイザーの使い分けは [検証と配布](release-candidate.md) にまとめています。

## 標準ライブラリの依存関係をたどる

次の図の矢印は、左の処理が右の型や関数を使うことを示します。自動で登録されるライブラリのうち、変更の影響が複数のファイルに及ぶ代表例です。型引数やオーバーロードによって呼び出し先が変わるので、実際の型を使った例でも確認します。

```text
Float の十進変換 ──→ BigInt ──→ Vec<Int> のハッシュ（BigInt のハッシュ時）
Combinations ─────→ ModInt

Counter ──┬───────→ OrderedDict
          └───────→ OrderedSet ──→ OrderedDict
MultiSet ─────────→ OrderedDict

Dijkstra 法 ──┬───→ Graph（グラフを渡す場合）
              └───→ PriorityQueue
```

- 数値変換は `core/float.rusk` と `math/big-int.rusk`、配列のハッシュは `collections/hash.rusk` にあります。十進変換の実行にハッシュ計算は不要です。
- `data_structures/ordered-dict.rusk` の比較や削除を変更するときは、集合の境界検索、多重集合の重複削除、カウンタの頻度順も確認します。
- `graph/shortest-path.rusk` では重み付きの経路探索で `data_structures/priority-queue.rusk` を使います。距離と頂点の組を比較する関数も確認します。

[明示的に取り込む補助ライブラリ](modules.md) には、次のファイル間の依存があります。こちらは `rusk dependencies` でも確認できます。

```text
graph/dijkstra.rusk     → collections/int-min-heap.rusk
graph/tree-queries.rusk → graph/adjacency.rusk
```

## 型の要求と渡し方を確認する

`cargo build --release --locked` の後、`python3 tools/api_contracts.py` で `target/api-contracts.json` を生成できます。CI と `tools/test.py --suite checks` でも検査します。

- `public` は公開宣言ごとの ID、署名、各引数のコピー渡し・参照渡し、前提条件と計算量です。フィールドと列挙子は所有型もキーに含めます。参照渡しは書き換え可能な引数を要求します。実際に書き換えるかは操作に依存します。
- `generic_families` はモジュールで使う暗黙の要求を整理したものです。個々の宣言の `generic_family` から引けます。例えば `sum(values)` は`T: Default` を要求して初期値を `T::default()` で作り、`sum(values, initial)` は呼び出し側の値を使います。モジュールの全要求を型の生成時に一括検査する仕組みはありません。
- `protocols` は言語から使う名前と処理系の内部演算の分類です。`internal_declarations` は標準ライブラリにある両端が二重アンダースコアの宣言です。`__iter_item__` のようにライブラリの補助関数として呼ばれるものもあります。

新しいジェネリック宣言を含むモジュールでは `tools/api_contracts.py` の `FAMILIES` に型の要求を追加します。新しいフックは `PROTOCOLS` と呼び出し経路のテストを更新します。検査は構文処理と HIR に現れる名前の文字列リテラルを照合し、複合代入名は二項演算から組み立てます。結合則や比較の推移律など、利用者が渡す演算の性質はこの検査の対象外です。
