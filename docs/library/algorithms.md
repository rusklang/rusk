# 関数を使う操作とデータ構造

関数の引数・戻り値は通常どおり共有です。無名関数の型は生成位置ごとに固有で、引数型は明示します。[関数と捕捉](../reference/closures.md) に文法とコピーの規則をまとめています。

## 列の変換・判定・集計

以下の`source`には、標準では配列・整数範囲・辞書・集合・対応する反復状態を渡せます。入力に`__iter__`があり、取得した反復状態が`__iter_has_next__`・`__iter_next__`を提供することが必要です。各反復型の対応は[型の一覧](../reference/types.md)を参照してください。表の`T`は取り出す要素、`U`は変換結果の型を表します。

| API | 結果・評価 |
|---|---|
| `map(source, operation)` | `T -> U` の変換を遅延実行するイテレータ。戻り値の`U`はUnit以外 |
| `filter(source, predicate)` | `T -> Bool` が真の要素を共有して通す遅延イテレータ |
| `to_vec(source)` | 残りの要素を消費して `Vec<T>` に共有格納 |
| `all(source, predicate)` | 最初の偽まで消費して偽を返す。空なら真 |
| `any(source, predicate)` | 最初の真まで消費して真を返す。空なら偽 |
| `fold(source, initial, operation)` | 初期値をコピーし、左から `operation(accumulator, element)` の結果へ順に結び直して返す |
| `scan(source, initial, operation)` | 初期値と各集計結果をコピーして保存する配列。N要素の入力にN+1個の結果 |

mapの結果を走査するだけなら、結果型のコピー操作は必要ありません。イテレータ自体をコピーする場合は、保持する反復・関数・値のコピー操作が必要です。

配列や範囲を渡すと新しい走査を作り、既存の遅延イテレータを渡すとその残りを消費します。`all`・`any` は短絡し、`fold`・`scan` は最後まで走査します。判定結果は `Bool`、集計結果は初期値と同じ型が必要です。

```rusk
let a := [1, 2, 3];
wt a.map((x: Int) => x * 2).to_vec();          // 2 4 6
wt a.fold(10, (sum: Int, x: Int) => sum + x);  // 16
wt a.scan(0, (sum: Int, x: Int) => sum + x);   // 0 1 3 6
wt a.all((x: Int) => x > 0), a.any((x: Int) => x == 2); // Yes Yes
```

`scan` は各段階を再帰的にコピーするので、更新型の操作が同じ蓄積オブジェクトを返しても、それ以前の結果が書き換わりません。`fold` は各戻り値を共有して次へ渡します。コールバックが入力の要素を返したり更新したりする場合は、その共有・更新が観測されます。

時間は消費した要素数と操作・コピーのコストに依存します。遅延変換の走査状態は列全体を保存しません。`to_vec` と `scan` は結果全体の領域を使います。

### 読み取り専用の配列 { #readonly-iteration }

読み取り専用の配列からも、要素や共有先を変更しないコールバックで `map`・`filter` を走査できます。

```rusk
readonly let values := [1, 2, 3];
for (i, value) in values.filter((readonly x: Int) => x >= 2).enumerate() {
    wt i, value;
}
for doubled in values.map((readonly x: Int) => x * 2) {
    wt doubled;
}
```

出力は順に `0 2`、`1 3`、`2`、`4`、`6` です。`filter` は先読みした要素を元の配列と共有します。`map` の結果が元の要素を共有する場合も、読み取り専用の制約が引き継がれます。新しく計算した独立の値は更新できます。コールバックが要素を書き換えたり外部に保持したりする可能性を処理系が除けない場合は、読み取り専用の走査を拒否します。

`all`・`any`・`fold`・`scan` も読み取り専用の配列や、読み取り専用の配列から作った `map`・`filter` の結果を受け取れます。コールバックは元の要素を書き換えず、外部に保存しないものを使います。`fold` の累積値が元の要素を共有するようになった場合は、その後の反復でも、その値を読み取り専用として扱います。`scan` は各段階で要素型のコピー規則に従って結果を保存します。

`to_vec` は新しい配列を作り、走査から受け取った要素を共有します。新しい配列に要素を追加できますが、元の要素を読み取り専用で受け取った場合は、配列化した後もその要素や別名を通じて更新できません。`map` が新しく計算した独立の値なら、その要素は更新できます。

## 添字付き・同時・逆向き・刻み付き走査 { #iteration-adapters }

| API | 結果 |
|---|---|
| `enumerate(source)`・`enumerate(source, start: n)` | 各要素を`(Int, T)`で返す。既定の開始値は0 |
| `zip(left, right)` | 左右2列の要素を`(A, B)`で返す |
| `reversed(source)` | 配列、文字列、整数範囲、刻み付き範囲を末尾から走査 |
| `step_by(source, step)` | 整数範囲の先頭から正の `step` ずつ進む `SteppedRange` を返す |

```rusk
let a := [2, 4];
for (i, value) in a.enumerate(start: 1) {
    value += i;
}
for pair in zip(a.reversed(), 0 .. 2) {
    wt pair;
}
```

出力は`6 0`、`3 1`です。取り出した配列要素と文字は元の値を共有します。範囲から取り出す整数とenumerateの添字はその都度作ります。Intの最大値を添字として返した後、さらに要素があれば実行時エラーです。

開始添字を位置引数で渡す従来の `a.enumerate(1)` も使えます。

```rusk
let range := (2..10).step_by(3);
wt range.to_vec();             // 2 5 8
wt range.reversed().to_vec();  // 8 5 2
```

`step_by` は最初と最後に通る値、刻み幅を保持し、必要な値を順に生成します。空区間は空のままです。刻み幅が `0` 以下なら実行時エラーです。作成・逆順化・1回の反復にかかる時間と、走査状態の領域はそれぞれ O(1) です。`SteppedRange` から走査を始めるたびに先頭を使い、`reversed()` は独立した逆順の走査状態を返します。

zipは各位置で左、右の順に次の要素の有無を調べ、片方だけ終われば実行時エラーにします。両方に要素があれば左、右の順に取り出します。filterは有無の確認中にも候補を消費できます。短絡した走査では到達していない位置の長さを確認しません。左右には独立して進む走査状態を渡します。同じ配列を左右へ渡すと、配列を共有する別々の走査状態が作られます。

既存のイテレータを渡すと現在の位置から進みます。`copy`は各入力の進行状態をその型のコピー規則で複製します。配列の逆向き走査は構造変更を検出します。文字列では逆向きの走査状態や取り出した文字の共有が残る間、長さの変更が実行時エラーになります。整数範囲の逆向き走査は空の範囲を空のまま扱います。

## 合計と最小・最大 { #aggregation }

| API | 結果 |
|---|---|
| `sum(source)` | 読み取り専用修飾を除いた要素型の `T()` を初期値とし、走査順に `+` で加算 |
| `sum(source, initial)` | 指定した初期値から加算。空なら初期値そのものを共有して返す |
| `min(source)`・`max(source)` | 要素の`<=>`で最小・最大となる値を`Option<T>`で返す |
| `argmin(source)`・`argmax(source)` | 最小・最大となる位置を`Option<Int>`で返す |
| `min_by_comp`・`max_by_comp`・`argmin_by_comp`・`argmax_by_comp` | 第2引数に`(T, T) -> Bool`の比較関数を指定 |

```rusk
let a := [3, 1, 1, 2];
wt sum(1 .. 4), sum(1 .. 4, 10);
wt min(a)?!, max(a)?!, argmin(a)?!, argmax(a)?!;
```

出力は`6 16`、`1 3 1 0`です。`sum`は初期値をそのまま最初の加算へ渡し、各段階で通常の`+`が返す値を次の累積値にします。初期値を省略した場合は、要素型の先頭の `readonly` を外した型の引数なしコンストラクタを使います。空ならその初期値を返します。整数は0、Floatは正のゼロ、Strは空文字列です。Int・Int128は各加算のオーバーフローを検査します。`sum([])`は`Vec<Int>`として扱います。

たとえば `Vec<readonly Int>` の `values.sum()` は `Int` を返し、空なら `0` です。読み取り専用の配列や要素型を持つ走査では、加算が元の要素を変更しないと確認できる場合に `sum` を使えます。加算が要素を共有して返す場合、その読み取り専用の制約は集計結果にも残ります。読み取り専用の配列に `min`・`max` を使うと、選ばれた要素を `Option` から取り出しても読み取り専用の制約が続きます。`argmin`・`argmax` の位置は走査開始から数え、元の要素と独立した値を返します。

最小・最大は空なら`None`です。同値なら最初の要素を選び、値は元の要素を共有します。位置は今回の走査の先頭を0として数えます。比較関数を指定する場合は、比較関数付きソートと同じ厳密弱順序が必要です。NaNを含み得るFloatを集計する例は`min_by_comp(values, total_less)`です。

これらの集計は一度の走査で結果を求めます。2つのIntを比べる`min(a, b)`・`max(a, b)`も使えます。

## 条件付き二分探索

`first_true(left: Int, right: Int, predicate)` は半開区間 `[left, right)` から、条件が初めて真になる位置を返します。全て偽なら `right`、空なら条件を呼ばず `right` を返します。`left > right` は位置付きエラーです。

```rusk
let target := 40;
wt first_true(0, 100, (x: Int) => x * x >= target); // 7
```

条件は `Int -> Bool` で、区間内で偽から真へ単調に変化する必要があります。中点の計算は符号付き64ビットの端をまたぐ区間でもオーバーフローしないようにします。条件の呼び出しはO(log(区間幅+1))回です。条件へ渡した整数を書き換えても探索中の境界を直接変更することはできません。

## キー付き・比較関数付きソート { #sorting }

| API | 条件 |
|---|---|
| `sort_by_key(values, key)` | 各要素 `T` から `<=>` を持つキー `K` を返す |
| `sort_by_comp(values, compare)` | `(T, T) -> Bool`。左を右より前に置くなら真 |

どちらも元の配列を安定ソートし、戻り型は `Unit` です。同値の要素は元の順を保ちます。配列の外側の同一性と、要素の共有を保ちます。並べ替えは走査を無効にする構造変更です。

キー関数は元の順に各要素について一度ずつ実行し、その戻り値を直ちにコピーして保存します。後のキー評価が共有先を更新しても、保存済みのキーは変わりません。空配列では呼びません。キー型にはコピーと順序比較が必要です。基本型・対応する配列・タプルに加え、必要な操作を定義した構造体なども使えます。

```rusk
struct Point { x: Int; y: Int; }
let points := [Point { x: 2, y: 0 }, Point { x: 1, y: 9 }];
sort_by_key(points, (p: Point) => (p.x, p.y));
for p in points { wt p.x, p.y; } // 1 9、2 0の順
sort_by_comp(points, (a: Point, b: Point) => a.x > b.x);
```

比較関数は厳密弱順序を満たす必要があります。`compare(a, b)` と `compare(b, a)` が両方偽なら同値です。同じ値では偽を返し、順序と同値性は推移的である必要があります。FloatにNaNが含まれ得る場合は、例えば`sort_by_comp(values, total_less)`で符号付きゼロとNaNを含む順序を使います。Floatの通常の`<`だけではNaNを含む値の厳密弱順序になりません。 [Floatの比較](../reference/operators.md#total-order)

コールバックから元の配列を構造変更した場合はエラーにします。キー関数は記述した順に捕捉状態を更新でき、要素の中身の更新にも通常の共有規則が適用されます。保存済みのキーはその後の更新から独立します。比較関数は要素や順序に影響する状態を更新しないでください。厳密弱順序や副作用のないことを型で証明する仕組みはありません。ソートはO(N log N)回程度の比較とO(N)の追加領域を使い、キー方式にはN回のキー評価・コピーが加わります。

## 比較関数付き優先度キュー

`PriorityQueue`は`data_structures/priority-queue.rusk`で定義され、自動読み込みされます。

```rusk
let queue := PriorityQueue([3, 1, 2], (a: Int, b: Int) => a < b);
queue.push(0);
wt queue.top(), queue.pop(), queue.pop(); // 0 0 1
```

| API | 内容 |
|---|---|
| `PriorityQueue(values, compare) -> PriorityQueue<T,F>` | 初期配列をコピーしてO(N)でヒープを構築 |
| `push(queue, value)` | 値を再帰的コピーして追加。O(log N) |
| `top(queue) -> T` | 最優先の値の独立したコピー。削除しない |
| `pop(queue) -> T` | 最優先のオブジェクトを削除して共有で返す。O(log N) |
| `len(queue) -> Int` / `is_empty(queue) -> Bool` | 個数・空かどうか。O(1) |

`compare(a, b)` が真なら `a` を優先します。`a < b` で最小、`a > b` で最大の値を先に取り出せます。同順位の取り出し順は保証しません。比較中にキュー自身を変更しないでください。比較は厳密弱順序が必要で、キューに要素がある間に捕捉状態の変更などで順序を変えないでください。

`top`・`pop` は空なら位置付きエラーです。現在の`top`はコピーを返し、取得結果を更新しても内部の値を変更しない規則です。readonly注釈の有無によって返却方式は変わりません。内部フィールドは通常の構造体ですが、直接変更するとヒープの前提が崩れます。`copy(queue)` は値と比較関数の捕捉環境をコピーします。これらは各型の`__copy__`に従うため、手動コピーが共有を残す場合は独立性もその実装に従います。

空から作る場合も、配列の要素型を明示します。次はIntを格納する独立した実行例です。

```rusk
let empty: Vec<Int> := [];
let queue := PriorityQueue(empty, (a: Int, b: Int) => a < b);
queue.push(3);
queue.push(1);
wt queue.pop(), queue.pop();
```

出力は`1 3`です。

## 演算を指定するセグメント木

`SegTree`は`data_structures/segtree.rusk`で定義され、自動読み込みされます。

```rusk
let seg := SegTree([1, 2, 3, 4], 0, (a: Int, b: Int) => a + b);
wt seg.prod(1, 4); // 9
seg.set(2, 10);
wt seg.get(2), seg.prod(0, 4); // 10 17
wt seg.max_right(0, (sum: Int) => sum <= 4); // 2
wt seg.min_left(4, (sum: Int) => sum <= 14); // 2
```

初期配列に `ValueArray<Int>` を渡すと、整数値を直接格納する `IntSegTree` を作ります。`SegTree(ValueArray([1, 2, 3, 4]), 0, (a: Int, b: Int) => a + b)` と書けます。点更新・区間集計・境界探索の呼び方は共通です。

| API | 内容 |
|---|---|
| `SegTree(values, identity, operation) -> SegTree<T,F>` | 初期配列からO(N)で構築 |
| `set(seg, position, value)` | 点をコピーで更新。O(log N) |
| `get(seg, position) -> T` | 点の独立したコピー |
| `prod(seg, left, right) -> T` | 半開区間 `[left, right)` を集計。O(log N) |
| `max_right(seg, left, predicate) -> Int` | 左端を固定し、集計が条件を満たす最大の右端 |
| `min_left(seg, right, predicate) -> Int` | 右端を固定し、集計が条件を満たす最小の左端 |

位置は `0 <= position < N`、区間は `0 <= left <= right <= N`。空配列と空区間にも対応し、空区間の結果は単位元です。不正な位置・区間は `assert` で失敗します。

演算は `(T, T) -> T` で、結合的であり、`identity` は左右の単位元である必要があります。引数を更新せず独立した結果を返す規約に従ってください。可換である必要はなく、`prod` は左から右の順序を維持します。文字列連結や一次関数の合成も扱えます。

境界探索の条件は `T -> Bool`、単位元で真、区間を広げると真から偽へ単調に変化することが必要です。単位元で真であることは検査します。`left == N` なら `max_right` はN、`right == 0` なら `min_left` は0を返します。いずれもO(log N)回の集計・判定です。コピーと各要素型の操作のコストは別途加わります。

## 配列の末尾から取り出す

`pop_back(a: Vec<T>) -> T`は、末尾の格納先を削除して、そのオブジェクトへの共有を返します。既存の共有はそのまま生存します。空配列では位置付きエラー、走査中に使った場合は構造変更として検出します。


## examplesから移したアルゴリズム {#migrated-algorithms}

以下も標準で自動読み込みされ、includeは不要です。分野とファイル名は[shogo-library](https://github.com/shogo314/shogo-library)に合わせています。

| 定義ファイル | 関数 | 前提・計算量 |
|---|---|---|
| `math/modular-arithmetic.rusk` | `pow_mod(a, n, modulus)` | `n >= 0`・`modulus > 0`。O(log n)。Int128で積を計算し、Int範囲の正の法を扱う |
| `math/prime.rusk` | `is_prime(value)` | 奇数による試し割り。2未満はfalse。O(sqrt(n))。大きい素数の高速判定ではない |
| `string/z-algorithm.rusk` | `z_algorithm(text)` | 各接尾辞と全体の共通接頭辞長をVec<Int>で返す。O(n)。空文字列にも対応 |
| `dp/longest-common-subsequence.rusk` | `longest_common_subsequence(x, y)` | 文字列の最長共通部分列の長さ。時間O(nm)・領域O(m) |
| `graph/grid-graph.rusk` | `grid_shortest_path(grid, h, w)` | `#`を壁とする上下左右移動。左上から右下までの距離、到達不能なら-1。正の高さ・幅と全行の幅一致が必要。O(hw) |

優先度付きキュー・Union-Find・Fenwick木・セグメント木も、examplesにあった実装を標準へ移しています。Fenwick木は`FenwickTree`、点加算は`apply`、区間集計は`prod`、先頭からの集計は`prefix_prod`です。加算用の`SumSegTree`と演算を渡す`SegTree`は別の型として残しています。

## グラフの構築 { #graph-type }

`Graph(n)` は0始まりの頂点を n 個持つ空のグラフを作ります。`add_edge(u, v, weight)` は無向辺、`add_directed_edge(u, v, weight)` は u から v への有向辺を追加します。重みを省略すると1です。多重辺と自己ループも扱えます。

```rusk
let graph := Graph(4);
graph.add_edge(0, 1, 3);
graph.add_directed_edge(1, 2);
let distances := dijkstra(graph, 0);
wt graph.neighbors(1), distances[2].unwrap(), distances[3].is_none();
```

出力は `0 3 2 1 4 Yes` です。

| API | 規則 |
|---|---|
| `Graph(n, edges, directed: true)` | `(始点, 終点, 重み)` の配列をコピーして一括構築します。`directed` を省略すると無向辺を追加します。 |
| `len()`、`is_empty()`、`edge_count()` | 頂点数、頂点が空かどうか、辺数を O(1) で返します。無向辺は1本と数えます。 |
| `neighbors(v)` | v からたどれる `(行き先, 重み)` を追加順に返します。無向の自己ループは1件です。時間は結果の長さに比例します。 |
| `edges()` | `(始点, 終点, 重み, 有向か)` の列を追加順に返します。無向辺も追加時の端点の順です。時間 O(M) です。 |

空のグラフの構築は時間・領域とも O(N)、辺の追加は段階的に伸びる配列を使うため償却 O(1) です。範囲外の頂点は実行時エラーです。`neighbors` と `edges` の結果は独立したコピーです。

`dijkstra(graph, source)` は保持済みの隣接リストを使います。`topological_sort(graph)` と `strongly_connected_components(graph)` は無向辺を両方向にたどります。`minimum_spanning_forest(graph)` と `RootedTree(graph, root)` は無向辺だけのグラフを受け取ります。最小全域森が返す辺番号は追加順の0始まりです。

### 標準入力から読む { #graph-input }

頂点数 n と辺数 m を指定して `Graph` を読み込みます。名前付き引数は必要なものだけを好きな順で指定できます。

| 名前 | 既定値 | 意味 |
|---|---|---|
| `padding` | `-1` | 入力した各頂点番号に足す値。0始まりの入力には `0` を指定します。 |
| `weighted` | `false` | 真なら辺を `u v weight`、偽なら `u v` として読みます。重みを読まない場合は1です。 |
| `directed` | `false` | 真なら u から v への有向辺、偽なら無向辺です。 |

重み付き無向辺を読むには `in g(n, m, weighted: true): Graph;` と書きます。1始まりの重み付き有向辺は次のように読めます。

```rusk
in n, m: Int, g(n, m, directed: true, weighted: true): Graph;
wt dijkstra(g, 0)[n - 1].unwrap();
```

入力が `3 2 1 2 3 2 3 4` なら、出力は `7` です。位置引数で指定するときは shogo-library と同じ `padding, weighted, directed` の順で、末尾から省略できます。辺は入力順で、構築後の頂点番号は0始まりです。宣言済みの変数への `rd g(n, m, weighted: true);` でも同じ引数を使えます。辺数が負の場合や、補正した端点が `[0, n)` の範囲外の場合は実行時エラーです。

## グラフアルゴリズム {#graph-algorithms}

各操作は `Graph` に対して実行でき、独立した結果を返します。頂点番号は `0 .. n`、辺の重みは `Int`、距離と重みの合計は `Int128` です。

| API | 結果と条件 | 時間計算量 |
|---|---|---|
| `dijkstra(graph, source)` | 非負の重みに対する始点からの距離。到達不能は `None`。始点が範囲外か負の辺があると実行時エラー。 | `O(n + m log(m + 1))` |
| `topological_sort(graph)` | トポロジカル順序。閉路があれば `None`。 | `O(n + m)` |
| `strongly_connected_components(graph)` | 頂点のグループを縮約グラフのトポロジカル順で返す。グループ内の順序は未規定。 | `O(n + m)` |
| `minimum_spanning_forest(graph)` | 無向グラフの最小全域森の合計重みと採用した辺の番号。等重みの辺は追加順。負の重みも扱う。 | `O(n + m log(m + 1))` |

多重辺と自己ループを渡せます。頂点数0では、トポロジカル順序・強連結成分は空で、最小全域森は重み0と空の辺リストです。辺列を直接渡す場合は `dijkstra(n, edges, source)` など、`Graph` の位置に頂点数と辺列を指定する形も使えます。距離・最小全域森には `(from, to, weight)`、トポロジカル順序・強連結成分には `(from, to)` の配列を渡します。

```rusk
let routes := Graph(4, [(0, 1, 3), (1, 2, 4)], directed: true);
let paths := dijkstra(routes, 0);
wt paths[2].unwrap(), paths[3].is_none(); // 7 Yes

let directed := Graph(3, [(0, 1, 1), (1, 2, 1)], directed: true);
wt topological_sort(directed).unwrap(); // 0 1 2
directed.add_directed_edge(1, 0);
wt strongly_connected_components(directed).len(); // 2

let undirected := Graph(3, [(0, 1, 3), (1, 2, 4), (0, 2, 9)]);
let (weight, edges) := minimum_spanning_forest(undirected);
wt weight, edges; // 7 0 1
```

## Suffix Array と LCP 配列 {#suffix-array}

`suffix_array(s)` は空接尾辞を除く接尾辞の開始位置を辞書順で返します。`lcp_array(s, sa)` の要素 `i` は `sa[i]` と `sa[i+1]` から始まる接尾辞の最長共通接頭辞長です。両方とも `Str` と `Vec<Int>` に対応し、`Str` の添字・長さはバイト単位です。空入力の結果は空配列です。長さ1の入力でもLCP配列は空です。`sa` が正しい接尾辞順序になっていない入力は実行時に拒否します。返される配列は入力と独立です。

Suffix Array の計算時間は `O(n log n)`、LCP配列は `O(n)`、両方の補助領域は `O(n)` です。

```rusk
let sa := suffix_array("banana");
wt sa;                        // 5 3 1 0 4 2
wt lcp_array("banana", sa);   // 1 3 0 0 2
```

## 数論 {#number-theory}

- `extended_gcd(a, b)` は `Int` から `Int128` の組 `(g, x, y)` を返します。 `g >= 0` かつ `a*x + b*y = g` です。両方0なら `(0, 1, 0)`、`Int` の最小値も受け付けます。Euclid法の除算回数は `O(1 + log(min(|a|, |b|) + 1))` です。
- `crt(congruences)` は `(剰余, 法)` の列から最小非負解と周期の組を `Some` で返します。法が互いに素でなくても使え、解がなければ `None`、空入力は `Some((0, 1))` です。法は正である必要があります。途中の矛盾のない組の最小公倍数が `Int` を越えると実行時エラーです。各併合に拡張Euclid法を使います。
- `isqrt(n)` は `floor(sqrt(n))` を正確な `Int` で返します。負の入力は実行時エラーです。`Int` の範囲を二分探索し、高々32回の除算を行います。

```rusk
let (g, x, y) := extended_gcd(-15, 21);
wt g, -15i128 * x + 21i128 * y;      // 3 3
let (r, m) := crt([(-2, 6), (4, 8)]).unwrap();
wt r, m, isqrt(15);                 // 4 24 3
```

## 剰余整数と組合せ { #modint }

`ModInt<M>` は法を型に持ちます。法は2以上の `Int` で、構築時に検査します。`ModInt::<M>()` は0、`ModInt::<M>(x)` は負数も含めて `0 <= value < M` に正規化します。`value()` と出力文で代表値を取り出せます。

`ModInt998244353` と `ModInt1000000007` は、それぞれ `ModInt<998244353>` と `ModInt<1000000007>` の型エイリアスです。どちらも同名の関数で構築できます。例えば `ModInt1000000007()` は0を作り、`ModInt1000000007(x)` は整数 `x` を正規化します。

```rusk
let ways := [ModInt::<7>(); 2];
ways[0] += 1;
ways[1] += 10;
wt ways[0] + ways[1], ways[1] / 2;
let table := Combinations::<7>(5);
wt table.choose(5, 2), table.permute(5, 2);
```

出力は1行目が `4 5`、2行目が `3 6` です。加減乗除では `Int` をどちら側にも書けます。法は `ModInt` 側から決まり、異なる法の値同士は型エラーです。同じ法の値は `==`・`!=` で比較できます。加減乗算は O(1) で、積の中間値には Int128 相当の幅を使います。`pow(n)` または `**` は非負の指数に対して O(1 + log(n + 1))、`inv()` と除算は O(log M) です。逆元が存在しない値の `inv()` と、それを除数とする除算は実行時エラーです。

`Combinations::<P>(limit)` は P が素数で `0 <= limit < P` のとき、階乗と逆階乗を前計算します。構築は素数判定を含めて O(√P + limit + log P)、領域は O(limit + 1) です。`choose(n, k)` と `permute(n, k)` は O(1) で独立した `ModInt<P>` を返します。`n` が表の範囲外なら実行時エラー、有効な `n` に対して `k` が `[0, n]` の外なら0です。

## 座標圧縮 { #coordinate-compression }

```rusk
let a := [40, 10, 40];
let c := Compress(a);
wt c.ids(a);
wt c.id(40), c[0], c.bisect_left(30), c.bisect_right(40);
```

出力は1行目が `1 0 1`、2行目が `1 10 1 2` です。`Compress(a)` は `sort` と同じ全順序で、同順位の値に同じ番号を割り当てます。構築時に登録値をコピーし、`c[i]` は値のコピーを返します。`c = other` で表全体を置き換えると、`c` を共有している変数にも置き換えが反映されます。利用者定義の `copy` が比較に使う状態を共有する場合は、その状態を表の使用中に変更しないでください。

- `len()`・`is_empty()` は異なる登録値の個数と空判定です。
- `id(x)`・`ids(xs)` は登録済みの値の番号を返します。未登録の値、番号による逆引きの範囲外は実行時エラーです。
- `bisect_left(x)`・`bisect_right(x)` は x 未満・x 以下の登録値の個数を返します。未登録の境界値や空の表にも使えます。

入力数 N、異なる値の個数 U に対し、構築は O(N log N) 回の比較、番号と境界は O(log(U + 1)) 回の比較です。`ids` は入力ごとに検索し、逆引きは配列の参照1回と値のコピーで行います。

## 素数の篩と整数の補助関数 { #prime-sieve }

`PrimeSieve(limit)` は0以上の上限を含む最小素因数の表を O(limit + 1) 時間・領域で構築します。`sieve.is_prime(n)` は0以上の表内の値を O(1) で判定します。`sieve.factorize(n)` は素因数と指数の組、`sieve.divisors(n)` は正の約数を昇順に返します。両者は1以上の表内の値が対象です。1の分解は空配列、約数は `[1]` です。範囲外は実行時エラーです。

| API | 規則 |
|---|---|
| `ceil_div(a, b)` | Intの商を正の無限大に丸めます。ゼロ除算と結果の範囲外は実行時エラーです。 |
| `popcount(x)`・`trailing_zeros(x)` | Intの64ビット表現を使い、負数は2の補数として数えます。`trailing_zeros(0)` は64です。どちらも O(1) です。 |
| `argsort(values)` | 全順序で並べたときの元の添字を新しい配列で返します。同順位なら元の添字が小さい方が先です。比較 O(N log N) です。 |
| `inverse_permutation(p)` | `result[p[i]] == i` を満たす逆置換を O(N) で返します。重複や `[0, N)` の範囲外は実行時エラーです。 |

## 無向木の構築と入力 { #tree }

`Tree` は根を持たない無向木です。`Tree(n, edges)` は0始まりの無向辺 `(u, v)` の列から作り、各辺の重みを1にします。`Tree(g)` は無向の `Graph` から独立した木を作ります。入力の辺数が頂点数より1少なく、閉路がないことを検査します。頂点が0個の場合や、有向辺を含む場合は実行時エラーです。

```rusk
in n: Int, roads(n): Tree;
let rooted := RootedTree(roads, 0);
wt rooted.postorder();
```

入力が `4 1 3 1 2 3 4` なら、出力は `3 2 1 0` です。`in roads(n): Tree;` は n−1 本の1始まりの無向辺を読み、頂点番号を0始まりにします。0始まりの入力には `padding: 0` を指定します。`weighted: true` を指定すると、各辺を `u v weight` として読みます。`rd roads(n, ...);` でも同じ引数を使えます。

`roads.len()` は頂点数、`roads.neighbors(v)` は頂点に接する `(行き先, 重み)` を独立した配列で返します。`RootedTree(roads, r)` は r を根とする根付き木を作ります。根付き木の深さは根からの辺数です。

## 根付き木の走査 { #rooted-tree }

`RootedTree(tree, root)` は `Tree` を指定した根で根付け、反復DFSで巡回順を求めます。`RootedTree(graph, root)` と `RootedTree(n, edges, root)` でも構築できます。根・辺の頂点が範囲外の場合や、辺列が木を成さない場合は実行時エラーです。構築は時間・領域とも O(N) です。

```rusk
let roads := Tree(4, [(0, 2), (0, 1), (2, 3)]);
let tree := RootedTree(roads, 0);
wt tree.preorder();
wt tree.postorder();
wt tree.children(0), tree.depth(3);
```

出力は順に `0 2 3 1`、`3 2 1 0`、`2 1 2` です。兄弟は入力の辺順にたどります。`parent(v)` は根なら `None`、それ以外なら親を `Some` で返し、`depth(v)` は根からの辺数を返します。どちらも O(1) です。子の一覧と巡回順は独立した配列で、取得時間は結果の長さに比例します。

## 最短経路の復元 { #shortest-paths }

| 呼び出し | 探索の条件 | 時間 |
|---|---|---|
| `bfs(graph, source)` | 辺数が最小の経路を探す | O(V+E) |
| `zero_one_bfs(graph, source)` | 全辺の重みが0か1 | O(V+E) |
| `shortest_path_dijkstra(graph, source)` | 全辺の重みが非負 | O(V+E log(E+1)) |

いずれも `ShortestPaths` を返します。 `distance(target)` は `Option<Int128>`、`path(target)` は始点と終点を含む `Option<Vec<Int>>` です。到達不能なら `None`、始点までの経路は始点だけです。経路は独立した頂点列で、取得時間はその長さに比例します。`distances()` は全頂点への距離を頂点番号順に返します。重み付き探索で条件外の辺がある場合や、頂点番号が範囲外の場合は実行時エラーです。距離の配列だけが欲しい場合は既存の `dijkstra(graph, source)` も使えます。

```rusk
let graph := Graph(4, [(0, 1, 1), (0, 2, 0), (2, 1, 0)], directed: true);
let paths := zero_one_bfs(graph, 0);
wt paths.distance(1)?!, paths.path(1)?!, paths.path(3).is_none(); // 0 0 2 1 Yes
```

## 最長増加部分列と転倒数 { #lis-inversion }

`longest_increasing_subsequence(values)` は長さ、`longest_increasing_subsequence_lengths(values)` は各位置を末尾とする長さ、`longest_increasing_subsequence_restore(values)` は最長のものを一つ選び0始まりの添字列を返します。既定は狭義増加で、`strict: false` を指定すると非減少になります。

`inversion_number(values)` は `i < j` かつ `values[j] < values[i]` となる添字対を数え、結果を `Int128` で返します。同順位の対は数えません。いずれも全順序を使用し、O(N log(N+1))時間とO(N)領域で計算します。空配列に対する結果は0または空配列です。

```rusk
let values := [3, 1, 2, 2];
wt longest_increasing_subsequence(values), longest_increasing_subsequence(values, strict: false); // 2 3
wt inversion_number(values); // 3
```

## 木の問い合わせ・直径・全方位木DP { #tree-queries }

`Lca(RootedTree(tree, root))` は辺数で、`Lca(tree, root)` は辺の重みの和で距離を測ります。重みの和には負の重みも使えます。O(N log(N+1))時間・領域で前計算し、`lca(u, v)`、`ancestor(v, k)`、`distance(u, v)` にそれぞれ O(log(N+1))時間で答えます。`ancestor` は根より上なら `None`、負の `k` は実行時エラーです。

`tree_diameter(tree)` は直径の長さ、`tree_diameter_path(tree)` は長さと経路の頂点列を返します。既定は非負の重みで測り、`weighted: false` で辺数に切り替えられます。どちらもO(N)時間です。

```rusk
let tree := Tree(4, [(0, 1), (1, 2), (1, 3)]);
let queries := Lca(tree, 0);
wt queries.lca(2, 3), queries.ancestor(3, 2)?!, queries.distance(2, 3); // 1 0 2
wt tree_diameter(tree); // 2
```

`rerooting_dp(tree, identity, initial, merge, along, at_vertex)` は全頂点を根にしたDP値を頂点番号順に返します。`identity` は辺の状態を合成する `merge` の単位元、`initial` は頂点の状態型を指定する初期値です。`along(vertex_value, weight, edge_id)` で状態を辺越しに移し、`at_vertex(merged, vertex)` で頂点の値へ変換します。隣接辺は追加順に合成します。各演算は引数を変更せず独立した値を返してください。`rerooting_dp_with_edges` は頂点列に加え、各辺を切った両側の値を `(from, to, from側の値, to側の値)` として辺の追加順に返します。演算回数はどちらもO(N)です。
