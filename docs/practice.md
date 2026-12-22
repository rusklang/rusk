# 競技プログラミングの実践例

ここでは配列やグラフの添字を 0 始まりにします。各例は独立したプログラムです。動かし方は [入門](index.md)、提出用 C++20 の作り方は [コマンドライン](cli.md) を参照してください。

## どの機能を選ぶか

| 必要な操作 | 選択肢 | 見分け方 |
|---|---|---|
| 区間和 | [累積和・FenwickTree](tutorial.md) | 更新がないなら累積和、点加算を伴うなら Fenwick 木 |
| 区間最小値・関数合成 | [FoldableArray](collections.md) | 結合則と単位元があり、逆演算は不要 |
| 区間更新と区間集計 | [LazyFoldableArray](collections.md) | まとめて更新する作用と、複数の作用を合成する関数が必要 |
| 頻度・存在判定 | [Dict・Set・Counter](collections.md) | キー順の前後も必要なら順序付き辞書や集合、最頻値なら Counter |
| 到達可能性 | [UnionFind・Graph](algorithms.md) | 無向辺の追加だけなら連結成分を併合。向きや経路が必要ならグラフを保持 |
| 最短距離 | [bfs・zero_one_bfs・shortest_path_dijkstra](algorithms.md) | 辺数、重み 0/1、非負の重みの順に選ぶ。負の辺に Dijkstra 法は使えない |
| 文字列の接頭辞 | [z_algorithm・suffix_array・lcp_array](algorithms.md) | 元文字列の先頭と各位置の比較なら Z、接尾辞の辞書順を使うなら接尾辞配列 |

## 解答例から機能を探す

| 解答 | 読みどころ |
|---|---|
| [ABC283 A](../examples/atcoder/abc/abc283/abc283_a.rusk) | 整数の累乗を `a ** b` と書く |
| [ABC095 B](../examples/atcoder/abc/abc095/abc095_b.rusk) | 非空配列の最小値を `min()?!` で求め、ソートを省く |
| [ABC395 A](../examples/atcoder/abc/abc395/abc395_a.rusk) | 隣同士の比較を `all` に渡し、条件を満たさない位置で走査を終える |
| [ABC252 B](../examples/atcoder/abc/abc252/abc252_b.rusk) | `any` と配列を参照するラムダで条件に合う要素を探す |
| [ABC308 B](../examples/atcoder/abc/abc308/abc308_b.rusk) | `zip` で色と価格を組にして辞書に登録し、未登録なら `??` で既定値を使う |
| [ABC305 C](../examples/atcoder/abc/abc305/abc305_c.rusk) | `<?=` と `>?=` で長方形の上下左右の境界を更新する |
| [ABC125 C](../examples/atcoder/abc/abc125/abc125_c.rusk) | `scan` と `reversed` で左右から最大公約数を累積する |

ABC125 C では `scan(0, gcd)` の先頭に初期値 0 が入ります。`left[i]` は左から i 個、`right[n - i - 1]` は右から n − i − 1 個の最大公約数です。この二つの最大公約数を求めると、位置 i の要素だけを除けます。`gcd(0, x)` は正の x に対して x なので、両端も同じ式で扱えます。

## 連結性を 0 と 1 で答える

最初に頂点数 n と操作数 q を読みます。`0 u v` で無向辺を加え、`1 u v` で u と v がつながっているかを答えます。`wt` で真偽値を直接出すと `Yes` または `No` になるため、数字を要求する場合は `Int` に変換します。

```rusk
in n, q: Int;
let uf = UnionFind(n);
for i in 0 .. q {
    in kind, u, v: Int;
    if kind == 0 {
        uf.unite(u, v);
    } else {
        wt Int(uf.same(u, v));
    }
}
```

入力

```text
4 5
0 0 1
1 0 2
0 2 1
1 0 2
1 3 3
```

出力

```text
0
1
1
```

同じ頂点は辺がなくても連結です。経路圧縮とサイズによる併合で全体は O(n + q α(n)) 時間、O(n) 領域です。α は逆アッカーマン関数です。操作を巻き戻したい場合は `RollbackUnionFind` を選びます。[検証用の解答](../verification/library_checker/unionfind.test.rusk) も同じ形式です。

## 最短経路を辺の列として復元する

入力は頂点数、辺数、始点、終点の後に `始点 終点 重み` が並ぶ有向グラフです。`Graph` の読み取りは通常、頂点番号から 1 を引くので、0 始まりなら `padding: 0` を指定します。

```rusk
in n, m, source, target: Int;
in g(n, m, padding: 0, weighted: true, directed: true): Graph;
let paths = shortest_path_dijkstra(g, source);
if let Some(route) = paths.path(target) {
    wt paths.distance(target)?!, route.len() - 1;
    for i in 1 .. route.len() {
        wt route[i - 1], route[i];
    }
} else {
    wt -1;
}
```

入力

```text
4 4 0 3
0 1 2
0 2 7
1 2 1
2 3 4
```

出力

```text
7 3
0 1
1 2
2 3
```

経路は頂点の列なので、辺数は頂点数から 1 を引きます。始点と終点が同じなら距離も辺数も 0 です。終点へ到達できないときの `None` を先に分岐しておけば、距離を取り出せるのは経路がある場合だけです。辺数 m に対して O(n + m log(m + 2)) 時間、O(n + m) 領域です。[検証用の解答](../verification/library_checker/shortest_path.test.rusk) にも復元処理があります。

## 区間内の一次関数を順番に適用する

`f(x) = ax + b` の組を並べ、半開区間内の関数を左から順に適用します。左側の `f` を適用した後に右側の `g` を適用すると、合成結果の係数は `g.a * f.a` と `g.a * f.b + g.b` です。順番は交換できませんが、まとめ方は変えられます。単位元は `x` をそのまま返す `(1, 0)` です。

```rusk
struct Affine { a: Int; b: Int; }
fn compose(f: Affine, g: Affine) -> Affine {
    return Affine {
        a: g.a * f.a % 998244353,
        b: (g.a * f.b + g.b) % 998244353
    };
}

let fs = [Affine { a: 2, b: 1 }, Affine { a: 3, b: 4 }];
let seg = FoldableArray(fs, Affine { a: 1, b: 0 }, compose);
let h = seg.prod(0, 2);
wt (h.a * 5 + h.b) % 998244353;
seg.set(1, Affine { a: 1, b: 0 });
let k = seg.prod(0, 2);
wt (k.a * 5 + k.b) % 998244353;
```

初めは 5 → 11 → 37 となり、2 番目を単位元に変えると 11 になります。入力係数と初期値は 0 以上 998244353 未満とし、積和を `Int` に収めます。構築は O(n)、更新と区間積は 1 回 O(log(n + 1)) です。[更新と質問を入力から読む解答](../verification/library_checker/point_set_range_composite.test.rusk) では `Vec<Affine>` を使っています。

## 同じプログラムで境界を試す

正解が一つに決まらない問題では、経路や選んだ添字そのものが手元の解と違う場合があります。最短経路なら辺の存在・向き・重みの合計を、最長増加部分列なら添字と値の増加順を検査します。リポジトリでは [Library Checker の解答](../verification/library_checker/) に対して公式 checker を使います。[検証と配布](release-candidate.md) に実行方法があります。
