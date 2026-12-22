# ファイル分割と補助ライブラリ

## include の解決

`include "lib/math/int-basics.rusk";` のパスは、その行を書いたファイルのディレクトリを起点に解決します。取り込み先が別のファイルを取り込む場合も、各ファイルからの相対パスを使えます。ファイル名のエスケープは文字列の規則に従います。

- 名前空間は増えません。取り込んだ関数は通常の関数名で呼び出し、トップレベルの実行文は取り込んだ位置に入ります。
- 処理済みのファイルは、別の相対パスやシンボリックリンクから同じ実体を指した場合も重複して読みません。処理中のファイルへ戻る循環はエラーです。
- 読み込みの連鎖は起点を含めて 128 ファイルまでです。`#interactive` は起点のファイルだけに書けます。
- `rusk dependencies main.rusk` で実ファイルの一覧を、`rusk doc --file main.rusk` で取り込み先の宣言も含む一覧を調べられます。生成した C++20 を提出するときは取り込んだファイルを添付する必要はありません。

## 同梱 API とソース配布の補助関数

[API リファレンス](library/api.md) の公開宣言は自動的に使えます。ここで紹介する整数専用の 7 ファイルはリポジトリに入っている追加の実装です。以下の例は 0.2.4 のリポジトリ直下に `main.rusk` を置く前提です。実行ファイルだけをインストールした場合は、各節の対応する標準機能を利用できます。

### 整数と Fenwick 木

`lib/math/int-basics.rusk` の `int_min`・`int_max`・`int_abs` は O(1)、`int_sum` は n 要素を O(n) で加算します。絶対値と途中の合計は `Int` に収めます。通常は `min`、`max`、`abs`、`sum` を使えます。

`lib/collections/fenwick.rusk` は点の値を並べた配列を `fenwick_build` で O(n) 時間で内部表に書き換えます。以後の `fenwick_add` は 0 以上 n 未満の位置への加算、`fenwick_prefix` は先頭から 0〜n 個の和で、どちらも O(log(n + 1)) です。[チュートリアル](tutorial.md) の `FenwickTree` は内部表を型で区別できます。

```rusk
include "lib/math/int-basics.rusk";
include "lib/collections/fenwick.rusk";

let a = [1, 2, 3];
wt int_min(1, 2), int_max(1, 2), int_abs(-3), int_sum(a);
fenwick_build(a);
fenwick_add(a, 1, 4);
wt fenwick_prefix(a, 2);
```

### 整数辞書と最小ヒープ

`lib/collections/int-dictionary.rusk` は圧縮二分トライです。`nodes` と `root` を対にし、空の根は −1 とします。`int_dict_set` は追加・上書き、`int_dict_get_or` は未登録なら既定値を返します。64 ビットのキーに対し探索は最大 64 回の分岐で、配列への追加は償却定数時間です。内部の `int_dict_child` は有効な分岐位置とビット番号から O(1) で子を格納する位置を求め、`int_dict_leaf` は空でない根から葉へたどります。`int_dict_insert_leaf` は末尾に 3 要素を加えて葉の位置を返します。通常は `Dict<Int, Int>` を使えます。

`lib/collections/int-min-heap.rusk` は同じ長さのキーと値の配列を維持します。`int_heap_push` で追加し、空でないときに先頭を参照してから `int_heap_remove_min` で削除します。n 件に対して両操作は償却 O(log(n + 2))、先頭は O(1) です。比較方法を変えるなら `PriorityQueue` を使います。

```rusk
include "lib/collections/int-dictionary.rusk";
include "lib/collections/int-min-heap.rusk";

let nodes = [];
let root = -1;
int_dict_set(nodes, root, 8, 12);
wt int_dict_get_or(nodes, root, 8, 0);
let keys = [];
let values = [];
int_heap_push(keys, values, 5, 40);
int_heap_push(keys, values, 2, 10);
wt values[0];
int_heap_remove_min(keys, values);
wt values[0];
```

### 隣接リストと経路探索

`lib/graph/adjacency.rusk` の `graph_add_arc` は始点のリストの先頭へ有向辺を O(1) で加えます。`heads` は全頂点を −1 で初期化し、`next`、`destinations` は有向辺の本数だけ確保します。各辺に未使用の添字を割り当て、無向辺は向きを変えて 2 本加えます。

`lib/graph/dijkstra.rusk` の `dijkstra_int` は各辺に非負の重みを与え、頂点数 V の距離と親の配列を −1 で初期化して呼びます。辺数 E に対し初期化を含め O(V + E log(E + 2))。経路の加算が `Int` に収まる必要があります。自動で使える `shortest_path_dijkstra` は距離に `Int128` を使います。

```rusk
include "lib/graph/adjacency.rusk";
include "lib/graph/dijkstra.rusk";

let heads = [-1; 3];
let next = [0; 2];
let dest = [0; 2];
graph_add_arc(heads, next, dest, 0, 0, 1);
graph_add_arc(heads, next, dest, 1, 1, 2);
let weights = [3, 4];
let dist = [-1; 3];
let parents = [-1; 3];
dijkstra_int(heads, next, dest, weights, 0, dist, parents);
wt dist;
```

### 木の祖先と経路上の移動

`lib/graph/tree-queries.rusk` は `adjacency.rusk` を取り込みます。入力は n 頂点の空でない無向木とし、根には有効な頂点番号を渡します。`tree_traverse` は O(n) で親と距離を記入し、親が先に来る順序を返します。`tree_farthest` は空でない距離配列の最大位置を O(n) で求めます。

祖先の問い合わせでは辺数の深さが必要なので、重みは空配列にします。`tree_ancestor_table` は根の親を根自身とした親配列から O(n log(n + 1)) で倍増表を作ります。`tree_ancestor`、`tree_lca`、`tree_jump` はそれぞれ祖先、最小共通祖先、経路上の頂点を O(log(n + 1)) で求めます。移動が負または経路の範囲を越えると −1 を返します。対応する標準の型は `Tree` と `Lca` です。

```rusk
include "lib/graph/tree-queries.rusk";

let heads = [-1; 3];
let next = [0; 4];
let dest = [0; 4];
for i in 0 .. 2 {
    graph_add_arc(heads, next, dest, 2 * i, i, i + 1);
    graph_add_arc(heads, next, dest, 2 * i + 1, i + 1, i);
}
let weights = [];
let depth = [0; 3];
let parent = [0; 3];
wt tree_traverse(heads, next, dest, weights, 0, parent, depth);
let table = tree_ancestor_table(parent);
wt tree_farthest(depth), tree_ancestor(table, depth, 2, 1);
wt tree_lca(table, depth, 1, 2), tree_jump(table, depth, 2, 0, 2);
```
