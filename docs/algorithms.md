# アルゴリズム

整数専用の `int_dict_set`、`tree_jump`、`dijkstra_int` などは [補助ライブラリ](modules.md) の明示的な取り込みが必要です。

## 数論とビット演算

`lib/math/number-theory.rusk` は `Int` の `gcd`、`lcm`、`ceil_div`、`isqrt`、`is_prime` を提供します。`gcd` と `lcm` の結果は非負で、`Int` の範囲外ならエラーになります。`isqrt` は非負の整数の平方根を切り捨てます。

`pow_mod(a, n, m)` は非負の指数と正の法に対して `a` の `n` 乗の非負剰余を返します。中間の積が `Int` に収まらない場合も計算できます。

標準の `let sieve = PrimeSieve(limit);` は上限を含む最小素因数表を `Vec<Int>` に格納します。`sieve.is_prime(n)` は定数時間で判定し、`sieve.factorize(72)` は `[(2, 3), (3, 2)]`、`sieve.divisors(12)` は `[1, 2, 3, 4, 6, 12]` を返します。3つの問い合わせは篩を `ref` で受け取るため、先に変数に束縛します。

`lib/math/prime-sieve.rusk` の `smallest_prime_factors(limit)` は、上限を含む最小素因数の表を `Vec<Int>` で返します。表を作った後は `sieve_is_prime(table, n)` で定数時間の素数判定ができます。`prime_factorization(table, n)` は素数と指数を交互に並べます。たとえば 72 の結果は `[2, 3, 3, 2]` です。`divisors(table, n)` は正の約数を昇順に返します。

`floor_sum(n, m, a, b)` は、0 以上 n 未満の各 i について (a × i + b) / m を負の無限大方向に丸め、合計を `Int128` で返します。4 引数は `Int` で、n は非負、m は正、a と b は負でも構いません。たとえば `floor_sum(4, 3, -2, 1)` は 0 − 1 − 1 − 2 で −4 です。総和が `Int128` の範囲外なら実行時エラーになります。

`popcount(x)` は 1 の個数、`leading_zeros(x)` と `trailing_zeros(x)` はそれぞれ上位・下位から連続する 0 の個数、`bit_width(x)` は最上位の 1 までのビット数を返します。負数は 2 の補数表現で数えます。`bit_width(0)` は 0、`bit_width(-1)` は 64、`leading_zeros(0i128)` は 128 です。

`x.checked_shl(k)` と `x.checked_shr(k)` は、シフト量 k が負または型の幅以上なら `None`、それ以外は通常のシフト結果を `Some` で返します。幅は `Int` が 64、`Int128` が 128 です。左シフトで上位ビットが失われても、シフト量が有効なら成功します。

## 配列と順列

`lib/algorithms/scalar.rusk` は整数の `min(a, b)`、`max(a, b)`、`abs(x)` を提供します。`abs` に `Int` の最小値を渡すとオーバーフローの実行時エラーになります。

列を読み取る操作は `Sequence`、その場で更新する操作は `SequenceMut<T>` を使います。独自型に添字演算や反復の実装は不要です。`a.sort()` は要素の `Ord` を使って安定整列し、`a.reverse()` は順序を反転します。永続列や読み取り専用スライスも `a.sorted()` で昇順の `Vec` を作れます。`a.unique()` は隣り合う同値要素を一つにまとめて新しい長さを返すため、長さを変更できる `Vec` 専用です。

昇順の配列変数に対する `a.bisect_left(x)` と `a.bisect_right(x)` は、それぞれ初めて `x` 以上、または `x` より大きくなる添字を返します。該当要素がなければどちらも配列長を返します。`inversion_number(a)` は元の配列を保持し、転倒数を `Int128` で返します。

配列変数の `a.rotate(k)` は位置 `k` を先頭に移します。`a.nth_element(k)` は昇順で位置 `k` に来る要素を確定し、その前後を分割します。`a.partial_sort(k)` は小さい方から `k` 個を先頭に昇順で並べます。いずれも `0 <= k <= a.len()` が必要です。`nth_element` は `k == a.len()` で元の配列を保ちます。

要素型が同じなら、異なる型の昇順の2列も `merge_sorted` で併合できます。`set_union`、`set_intersection`、`set_difference`、`set_symmetric_difference` は重複の個数を考慮します。各値の左右の個数が3個と2個なら、結果に残る個数はそれぞれ3、2、1、1個です。結果の要素はコピーされます。

`partial_sum(a)` は各位置までの累積和、`adjacent_difference(a)` は先頭の値と各隣接差を返します。`inner_product(a, b, seed)` は同じ長さの配列の対応する要素を掛け、初期値に左から順に加えます。

`lib/algorithms/permutation.rusk` の `argsort(a)` は、値の昇順に並べた元の添字を返します。同じ値の添字は元の順序を保ちます。`inverse_permutation(p)` は 0 始まりの逆置換を返します。`a.reverse_range(left, right)` は半開区間を反転します。`a.next_permutation()` と `a.prev_permutation()` は配列を辞書順で次・前の順列に更新します。端に達するともう一方の端に戻して `false` を返します。

`for row in permutations([2, 1, 1]) { wt row; }` は `1 1 2`、`1 2 1`、`2 1 1` を順に出力します。各回に独立した配列を返し、途中で `break` できます。空配列にも順列が 1 個あります。

### 列の種類と計算量

長さを n とし、要素のコピー・比較やモノイド演算の時間は一定とします。引数のコピーと `to_vec` による全要素の取り出しは別途必要な場合があります。

| 操作 | 元の列へのアクセスと比較 | Vec・Array・Deque | 点操作が対数時間の木構造の列 |
| --- | --- | --- | --- |
| `bisect_left`、`bisect_right` | O(log(n+1)) 回の get と比較 | O(log(n+1)) | O(log²(n+1)) |
| `rotate`、`reverse`、`partition` | O(n) 回の get と set。partition の判定は n 回 | O(n) | O(n log(n+1)) |
| `sort`、`sort_by_comp` | O(n log(n+1)) 回の get・set・比較 | O(n log(n+1)) | O(n log²(n+1)) |
| `argsort` | O(n log(n+1)) 回の get と比較 | O(n log(n+1)) | O(n log²(n+1)) |
| `sort_by_key` | キーは入力順に各 1 回。get と set は各 n 回、キー比較は O(n log(n+1)) 回 | O(n log(n+1)) | O(n log(n+1)) |

`sorted` と `inversion_number` は `to_vec` で取り出した後、配列上で O(n log(n+1)) 時間かけて処理します。疎な列で n は未更新の位置も含む長さです。巨大な疎配列の全列化には O(n) の領域が必要です。二分探索は列を展開せず、必要な位置だけ読みます。

`lib/collections/int-dictionary.rusk` は整数キーと整数値の辞書です。空の配列 `nodes` と根の変数 `root = -1` を用意し、`int_dict_set(nodes, root, key, value)` で登録・更新、`int_dict_get_or(nodes, root, key, fallback)` で取得します。

## 文字列と動的計画法

`longest_common_subsequence(x, y)` は2つの文字列の最長共通部分列の長さを返します。`grid_shortest_path(grid, h, w)` は長さ `w` の文字列 `h` 行を受け取り、上下左右に移動して左上から右下までにかかる最少歩数を返します。`#` は壁で、到達不能なら `-1` です。行数と列数は正で、全行が指定した幅であることを検査します。

`z_algorithm(text)` は各接尾辞と文字列全体の共通接頭辞長を返します。

`lib/dp/longest-increasing-subsequence.rusk` は、比較できる要素の配列に対して `longest_increasing_subsequence(values, strict)` で全体の最長長、`longest_increasing_subsequence_lengths(values, strict)` で各位置を末尾とする最長長、`longest_increasing_subsequence_restore(values, strict)` で最長部分列の添字を返します。引数を省くか `strict: true` を渡すと狭義単調増加、`strict: false` を渡すと非減少です。

## グラフと木

`two_sat(n, clauses)` は n 個の真偽値に対し、すべての節を満たす割り当てを一つ `Option<Vec<Bool>>` で返します。節 `(i, f, j, g)` は「`x[i] == f` または `x[j] == g`」です。変数番号は 0 始まりで、同じ条件を 2 回並べるとその値に固定できます。たとえば `two_sat(1, [(0, true, 0, true)])` は `Some([true])` です。矛盾する場合は `None` です。

標準の `Graph(n)` は頂点番号が 0 から始まるグラフを作ります。`g.add_edge(u, v)` は重み 1 の無向辺を、`g.add_directed_edge(u, v, w)` は重み付き有向辺を追加します。`g.neighbors(u)` と `g.edges()` は追加順のコピーを返します。グラフを変数に束縛すると、`topological_sort(g)` は閉路があれば `None`、`strongly_connected_components(g)` は縮約グラフのトポロジカル順で成分を返します。

`in g(n, m): Graph;` は 1 始まりの無向辺を m 本読みます。0 始まりの重み付き有向辺は `in g(n, m, directed: true, padding: 0, weighted: true): Graph;` と書けます。末尾の位置引数は順に頂点番号に加える値、重みの有無、有向辺かどうかです。`rd g(...);` でグラフ全体を読み直せます。

`Tree(g)` は無向グラフのコピーを作り、頂点が1個以上で辺が木を成すことを検査します。`in roads(n): Tree;` は1始まりの辺を n−1 本読みます。0始まりの重み付き入力は `in roads(n, 0, true): Tree;` です。`let t = RootedTree(roads, root);` と書くと、`t.parent(v)` は根で `None`、`t.depth(v)` は根からの辺数を返します。`t.children(v)`、`t.preorder()`、`t.postorder()` は入力辺の順序に従う独立した配列を返します。

`bfs(g, s)` は辺数、`zero_one_bfs(g, s)` は重みが 0・1 の辺、`shortest_path_dijkstra(g, s)` は非負の重みを使って最短経路を求めます。無向グラフの `minimum_spanning_forest(g)` は最小全域森の合計重みと、採用した辺の入力順の添字列を返します。重みが等しい場合は添字の小さい辺を優先します。最短経路の結果の `.distance(v)` は `Option<Int128>`、`.path(v)` は始点からの頂点列を格納した `Option<Vec<Int>>` です。到達できない頂点ではどちらも `None` になります。

`let table = Lca(tree, root);` で倍増表を作ると、`table.lca(u, v)`、`table.ancestor(v, steps)`、`table.distance(u, v)` を O(log n) で求められます。距離は負の辺も含めて `Int128` で計算します。`tree_diameter_path(tree)` は非負の辺の重みで測った直径と頂点列を返します。辺数で測るには `tree_diameter_path(tree, weighted: false)` と書けます。

`rerooting_dp(tree, identity, initial, merge, along, at_vertex)` は、すべての頂点を根とした DP の値を返します。辺の状態を追加順で合成し、頂点の状態と辺の状態に別の型を使えます。`rerooting_dp_with_edges` は各辺を切った両側の値も返します。

`lib/graph/tree-queries.rusk` は整数配列の隣接リストで、根付き木の探索、最小共通祖先、祖先や経路上の頂点への移動を提供します。経路の範囲を外れる移動は `-1` を返します。`lib/graph/dijkstra.rusk` の `dijkstra_int` は、同じ隣接リストで非負の辺重みを扱い、距離と直前の頂点を参照引数に書き込みます。到達不能な頂点は `-1` です。距離の加算が `Int` の範囲を超えると実行時エラーになります。
