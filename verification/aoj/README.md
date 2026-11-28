# AOJ の解答例

Ruskで書いた46問・53解答です。基本入出力、配列・行列、ソート、二分探索、DPに加え、グラフ探索・木の問い合わせ・区間集計・差分制約・頻度集計も検証します。

`online-judge-tools/verification-helper` がAOJの公開テストケースを取得し、生成したC++20の実行結果を検証します。テストケースの独自コピーは収録しません。

```bash
python3 tools/test.py --suite public
oj-verify run verification/aoj/dpl_1_d.test.rusk
```

全テストの共通入口は `python3 tools/test.py` です。問題単位の `oj-verify` はPATH設定後に使えます。導入とCIの構成は [検証ガイド](../../docs/development/verification.md) を参照してください。

| 問題 | 解法・検証対象 | 解答 |
|---|---|---|
| [ALDS1_10_A](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_10_A) | 漸化式 | [alds1_10_a.test.rusk](alds1_10_a.test.rusk) |
| [ALDS1_10_B](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_10_B) | 区間DP | [alds1_10_b.test.rusk](alds1_10_b.test.rusk) |
| [ALDS1_10_C](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_10_C) | 文字列DP | [alds1_10_c.test.rusk](alds1_10_c.test.rusk) |
| [ALDS1_1_B](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_1_B) | ユークリッドの互除法 | [alds1_1_b.test.rusk](alds1_1_b.test.rusk) |
| [ALDS1_1_C](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_1_C) | 試し割り | [alds1_1_c.test.rusk](alds1_1_c.test.rusk) |
| [ALDS1_1_D](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_1_D) | 最小値の走査 | [alds1_1_d.test.rusk](alds1_1_d.test.rusk) |
| [ALDS1_2_A](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_2_A) | 隣接要素の交換 | [alds1_2_a.test.rusk](alds1_2_a.test.rusk) |
| [ALDS1_2_B](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_2_B) | 要素の交換 | [alds1_2_b.test.rusk](alds1_2_b.test.rusk) |
| [ALDS1_4_B](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_4_B) | 二分探索 | [alds1_4_b.test.rusk](alds1_4_b.test.rusk) |
| [DPL_1_A](https://onlinejudge.u-aizu.ac.jp/problems/DPL_1_A) | 最小枚数DP | [dpl_1_a.test.rusk](dpl_1_a.test.rusk) |
| [DPL_1_B](https://onlinejudge.u-aizu.ac.jp/problems/DPL_1_B) | 重さに関するDP | [dpl_1_b.test.rusk](dpl_1_b.test.rusk) |
| [DPL_1_D](https://onlinejudge.u-aizu.ac.jp/problems/DPL_1_D) | 標準ライブラリの最長増加部分列 | [dpl_1_d.test.rusk](dpl_1_d.test.rusk) |
| [DPL_1_E](https://onlinejudge.u-aizu.ac.jp/problems/DPL_1_E) | 文字列DP | [dpl_1_e.test.rusk](dpl_1_e.test.rusk) |
| [ITP1_1_A](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_1_A) | 入出力 | [itp1_1_a.test.rusk](itp1_1_a.test.rusk) |
| [ITP1_1_B](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_1_B) | 整数演算 | [itp1_1_b.test.rusk](itp1_1_b.test.rusk) |
| [ITP1_1_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_1_C) | 整数演算 | [itp1_1_c.test.rusk](itp1_1_c.test.rusk) |
| [ITP1_1_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_1_D) | 文字列と整数演算 | [itp1_1_d.test.rusk](itp1_1_d.test.rusk) |
| [ITP1_2_A](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_2_A) | 条件分岐 | [itp1_2_a.test.rusk](itp1_2_a.test.rusk) |
| [ITP1_2_B](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_2_B) | 比較と論理演算 | [itp1_2_b.test.rusk](itp1_2_b.test.rusk) |
| [ITP1_2_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_2_C) | ソート | [itp1_2_c.test.rusk](itp1_2_c.test.rusk) |
| [ITP1_2_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_2_D) | 比較と論理演算 | [itp1_2_d.test.rusk](itp1_2_d.test.rusk) |
| [ITP1_3_B](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_3_B) | 番兵とループ | [itp1_3_b.test.rusk](itp1_3_b.test.rusk) |
| [ITP1_3_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_3_C) | 番兵とループ | [itp1_3_c.test.rusk](itp1_3_c.test.rusk) |
| [ITP1_3_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_3_D) | 全探索 | [itp1_3_d.test.rusk](itp1_3_d.test.rusk) |
| [ITP1_4_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_4_D) | 集計 | [itp1_4_d.test.rusk](itp1_4_d.test.rusk) |
| [ITP1_6_A](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_6_A) | 反転 | [itp1_6_a.test.rusk](itp1_6_a.test.rusk) |
| [ITP1_6_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_6_D) | 多次元配列 | [itp1_6_d.test.rusk](itp1_6_d.test.rusk) |
| [ITP1_7_A](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_7_A) | 関数と条件分岐 | [itp1_7_a.test.rusk](itp1_7_a.test.rusk) |
| [ITP1_7_B](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_7_B) | 全探索 | [itp1_7_b.test.rusk](itp1_7_b.test.rusk) |
| [ITP1_7_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_7_C) | 行列の集計 | [itp1_7_c.test.rusk](itp1_7_c.test.rusk) |
| [ALDS1_2_C](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_2_C) | キー付き安定ソート・map | [alds1_2_c.test.rusk](alds1_2_c.test.rusk) |
| [ALDS1_4_D](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_4_D) | 捕捉した条件関数とfirst_true | [alds1_4_d.test.rusk](alds1_4_d.test.rusk) |
| [DSL_3_A](https://onlinejudge.u-aizu.ac.jp/problems/DSL_3_A) | 汎用セグメント木のmax_right | [dsl_3_a.test.rusk](dsl_3_a.test.rusk) |
| [DSL_3_A](https://onlinejudge.u-aizu.ac.jp/problems/DSL_3_A) | min_leftによる別解 | [dsl_3_a_min_left.test.rusk](dsl_3_a_min_left.test.rusk) |
| [GRL_1_A](https://onlinejudge.u-aizu.ac.jp/problems/GRL_1_A) | Graphの隣接辺と比較関数付き優先度キューによるDijkstra | [grl_1_a.test.rusk](grl_1_a.test.rusk) |
| [GRL_1_A](https://onlinejudge.u-aizu.ac.jp/problems/GRL_1_A) | 標準ライブラリのGraphとDijkstra | [grl_1_a_standard.test.rusk](grl_1_a_standard.test.rusk) |
| [ITP1_4_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_4_D) | タプルを蓄積するfoldの別解 | [itp1_4_d_fold.test.rusk](itp1_4_d_fold.test.rusk) |
| [ALDS1_4_C](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_4_C) | 文字列のSetとif式 | [alds1_4_c.test.rusk](alds1_4_c.test.rusk) |
| [ITP1_6_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_6_D) | 多次元一括入力の別解 | [itp1_6_d_bulk.test.rusk](itp1_6_d_bulk.test.rusk) |
| [ITP1_3_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_3_C) | try_read・ブロック式・ラベル付きbreak・タプルのif式 | [itp1_3_c_option.test.rusk](itp1_3_c_option.test.rusk) |
| [ALDS1_11_C](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_11_C) | BFSと重み1の0–1 BFSの距離 | [alds1_11_c.test.rusk](alds1_11_c.test.rusk) |
| [ALDS1_5_D](https://onlinejudge.u-aizu.ac.jp/problems/ALDS1_5_D) | 転倒数 | [alds1_5_d.test.rusk](alds1_5_d.test.rusk) |
| [DSL_1_B](https://onlinejudge.u-aizu.ac.jp/problems/DSL_1_B) | ポテンシャル付きUnion-Findと整数の差 | [dsl_1_b.test.rusk](dsl_1_b.test.rusk) |
| [DSL_5_B](https://onlinejudge.u-aizu.ac.jp/problems/DSL_5_B) | 長方形の重なりを求める2次元いもす法 | [dsl_5_b.test.rusk](dsl_5_b.test.rusk) |
| [GRL_5_A](https://onlinejudge.u-aizu.ac.jp/problems/GRL_5_A) | 重み付き木の直径 | [grl_5_a.test.rusk](grl_5_a.test.rusk) |
| [ITP1_7_C](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_7_C) | 2次元累積和による行・列の集計 | [itp1_7_c_prefix_sum.test.rusk](itp1_7_c_prefix_sum.test.rusk) |
| [ITP2_7_D](https://onlinejudge.u-aizu.ac.jp/problems/ITP2_7_D) | Counterによる点更新・個数と範囲出力 | [itp2_7_d.test.rusk](itp2_7_d.test.rusk) |
| [0029](https://onlinejudge.u-aizu.ac.jp/problems/0029) | Counterによる最頻単語 | [0029.test.rusk](0029.test.rusk) |
| [1595](https://onlinejudge.u-aizu.ac.jp/problems/1595) | 全方位木DPによる各頂点からの最遠距離 | [1595.test.rusk](1595.test.rusk) |
| [2971](https://onlinejudge.u-aizu.ac.jp/problems/2971) | 3つの剰余体の乗法で制約を照合するポテンシャル付きUnion-Find | [2971.test.rusk](2971.test.rusk) |
| [3372](https://onlinejudge.u-aizu.ac.jp/problems/3372) | LCAで求める頂点重み付き距離と、逆順に頂点を戻す直径の更新 | [3372.test.rusk](3372.test.rusk) |

[ITP1_3_Cのパターン分岐版](itp1_3_c_patterns.test.rusk)と、[ITP1_8_B](https://onlinejudge.u-aizu.ac.jp/problems/ITP1_8_B)の[解答](itp1_8_b.test.rusk)では、while let・タプル/文字列パターン・ガードを公開ケースで検証します。

[DPL_1_A](dpl_1_a.test.rusk)のDP更新は`<?=`、[ALDS1_1_D](alds1_1_d.test.rusk)の走査は`<?=`・`>?=`を使います。
