# 0.2.4 から 0.3.0 への移行

0.3.1 に移行するときは、このページに続いて [0.3.0 からの変更点](migration-0.3.1.md) も確認してください。

0.3.0 では型に必要な操作をトレイトで宣言します。旧名との互換期間はありません。まず型名と更新方法を直し、次に独自型の実装とジェネリック関数の制約を確認してください。

## 代入と添字更新

変数やフィールドへの `=` は初期化後も右辺の値をコピーします。0.2.4 の `__assign__` で独自に処理していた更新は、明示的なメソッド呼び出しに変更してください。`a[i] = x` の `__setitem__` は `IndexSet::index_set` に、`a += x` は `AddAssign::add_assign` に移します。

## コールバックの制約

`fn apply<F>(f: F, x: Int) -> Int { return f(x); }` には `F: Callable` を追加します。関数を直接呼ぶ場合に加え、`map` や `fold` などに渡す場合にも必要です。関数値を保持するだけの型には制約を付けず、呼び出す操作に付けます。具体例は[コールバックを受け取る関数](functions.md#callable)を参照してください。

## 標準ライブラリ内の名前解決

標準ライブラリの中で自由関数を呼ぶときは、利用者の同名関数を候補から外します。たとえば利用者が `Some(x: Int) -> Int` を定義しても、`argmin` の内部では引き続き `Option<Int>` を構築します。利用者のコードからは自分の `Some(1)` と `Option::<Int>::Some(1)` を使い分けられます。自作型の演算や比較を標準のアルゴリズムに渡すには、対応するトレイトを実装します。

## 配列と区間集約

| 0.2.4 | 0.3.0 | 移行時の注意 |
|---|---|---|
| `Array<T, N>` | `StaticArray<T, N>` または `[T; N]` | 新しい `Array<T>` は構築時に長さを決定 |
| `ArrayIter` | `StaticArrayIter` | 通常は `for` で走査 |
| `SegTree` | `FoldableArray` | モノイドか、単位元と二項関数を渡す |
| `SumSegTree` | `RSumQ(values, zero)` | 戻り値の型は `FoldableArray<T, SumMonoid<T>>` |
| `LazySegTree` | `LazyFoldableArray` | `apply_range` を `apply` に変更 |
| `PersistentSegTree` | `PersistentFoldableArray` | `updated` を `set` に変更し、戻り値を保存 |

以前の `PersistentSegTreeNode` と木の内部フィールドは公開しません。長さには `len()`、要素の参照には `get(i)`、列の取り出しには `to_vec()` を使います。木の容量、遅延フラグ、根の配置には依存できません。演算や単位元を再利用する場合は構築に渡したモノイドを保持してください。

```rusk
let a = PersistentFoldableArray([2, 3, 5], SumMonoid(0));
let b = a.set(1, 7);
wt a.prod(0, 3), b.all_prod();
```

出力は `10 14` です。通常版では `a.set(1, 7);` が元の列を更新します。疎な列、動的な列、反転や遅延作用の使い方は[コレクションとデータ構造](collections.md)を参照してください。

## 独自型とジェネリック関数

演算用の特殊関数を定義していた場合は、対応するトレイトの `impl` に移します。たとえば合計には加算を定義し、初期値を省く場合は `Default` も実装します。明示した初期値から計算する関数では加算だけで足ります。

```rusk
fn twice<T: Add<T, Output = T>>(x: T) -> T {
    return x + x;
}
wt twice(6), twice("ab");
```

出力は `12 abab` です。ジェネリック関数の定義にも必要な制約を書きます。入力には `Readable`、出力には `Writable`、走査には `IntoIterator` と `Iterator` を使います。辞書のキーには `Eq + Hash` が必要です。コピー渡しが基本で、引数を変更する関数の定義側にだけ `ref` を書く規則は従来どおりです。

## 公開 API の対応表

[0.2.4 の全 691 宣言と移行先の一覧](../compatibility/0.2.4/stdlib.tsv)にはオーバーロードごとに旧モジュール、旧シグネチャ、新しい名前と API の見出し ID を記録しています。「同一宣言」は宣言の文字列が一致することを表します。内部で呼ぶ演算やエラーの条件も確認してください。「非公開」の項目は内部構造への直接アクセスをやめ、上記の公開操作に置き換えてください。

## 列アルゴリズムの型引数

`find`、`contains`、整列・二分探索・反転・選択・順列操作、`partial_sum`、`adjacent_difference` では列の型が先頭の型引数になりました。通常は `find([4, 5], 5)` のように推論に任せられます。明示する場合は `find::<Int>([4, 5], 5)` を `find::<Vec<Int>, Int>([4, 5], 5)` に変更してください。比較関数版の型引数は列、要素、比較関数の順です。`merge_sorted`、集合演算、`inner_product` は左の列、右の列、要素の順です。

空判定の自由関数は `is_empty<S: HasLen>(a: S)` に統一しました。独自型は `HasLen` を実装すると、既定の `empty()` とこの自由関数を使えます。標準の列が実装する操作は[列の共通操作](collections.md)を参照してください。

列の `contains` は明示指定でも推論でも要素の `PartialEq` で比較します。文字列内の文字または部分文字列を探す場合は、型引数を付けずに `"abc".contains('b')` や `"abc".contains("bc")` と書きます。
