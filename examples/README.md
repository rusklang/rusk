# Ruskの実行例

リポジトリのルートで次のコマンドを実行すると、A+Bの結果は `42` になります。別の例を試すときはファイル名と入力を差し替えてください。

```bash
rusk compile examples/aplusb.rusk -o /tmp/example.cpp
g++ -std=c++20 -O2 /tmp/example.cpp -o /tmp/example
printf '10 32\n' | /tmp/example
```

| 試したいこと | 例 |
|---|---|
| 入出力とループ | [A+B](aplusb.rusk)、[整数を読みながら合計](language/sum.rusk)、[配列の反転](language/array.rusk) |
| 共有・コピー・型 | [同じ整数を共有する名前](language/sharing.rusk)、[readonly](language/readonly_types.rusk)、[再帰型](language/recursive_types.rusk)、[コンパイル時の値引数](language/value_arguments.rusk) |
| 分岐と関数 | [enum](language/enums.rusk)、[パターン照合](language/patterns.rusk)、[ブロックとループラベル](language/blocks_and_labels.rusk)、[ローカル関数](language/local_functions.rusk)、[最小・最大演算子](language/minmax.rusk) |
| 配列と探索 | [配列をまとめて読み込んで集計](algorithms/array_sum.rusk)、[頻度表](algorithms/frequency.rusk)、[ソートと二分探索](algorithms/sort_search.rusk)、[グリッドBFS](algorithms/grid_bfs.rusk) |
| 整数のアルゴリズム | [最大公約数](algorithms/gcd.rusk)、[繰り返し二乗法](algorithms/pow_mod.rusk) |
| 標準ライブラリ | [走査を組み合わせる](library/iteration_adapters.rusk)、[集計](library/aggregation.rusk)、[順序と比較](library/ordering.rusk)、[浮動小数点](library/float.rusk)、[128ビット整数](library/int128.rusk) |
| C++との接続 | [externの契約](extern/extern_contracts.rusk)、[関数参照](extern/native_type_function_references.rusk)、[暗黙の呼び出し](extern/implicit_calls.rusk)、[別ファイルのC++を使う](extern/runtime_resources/example.rusk) |

## AtCoder の解答例

[AtCoder の解答例一覧](atcoder/README.md)では、問題と解法を大会ごとに探せます。[ModInt を使う数え上げ DP](atcoder/awc/awc0209/awc0209_d.rusk)、[優先度キューを使う整列クエリ](atcoder/abc/abc217/abc217_e.rusk)、[LCA と Fenwick 木を使う木の距離](atcoder/abc/abc294/abc294_g.rusk)、[OrderedDict を使う区間の分割と統合](atcoder/typical90/typical90_ac.rusk)などがあります。

[公開ケースによる検証](../verification/README.md)には、[Graph を使う最短路](../verification/aoj/grl_1_a_standard.test.rusk)や[Fenwick 木](../verification/library_checker/point_add_range_sum.test.rusk)の解答があります。

Library Checker の Range Affine Range Sum では、`ModInt` と構造体を使う汎用 `LazySegTree` の性能を公式入力で測れます。 [解答例](library_checker/range_affine_range_sum.rusk) [測定手順](../docs/development/performance.md#測定する)
