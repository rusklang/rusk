"""Cross-check a curated competitive programming comparison against Rusk doc --json."""
import argparse
import csv
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
# A mapping records similar operations, not an equivalence of every overload or constraint.
# For gaps, the fourth column lists names to review when they appear in the public API.
ROWS = """ACL|dsu|対応|UnionFind unite same leader|連結判定と併合
ACL|fenwicktree|対応|FenwickTree prefix_prod|一点更新と累積
ACL|segtree|対応|FoldableArray max_right min_left|区間取得と境界探索
ACL|lazysegtree|一部|LazyFoldableArray apply|遅延区間更新あり。遅延版の境界探索は未提供
ACL|scc|対応|strongly_connected_components|強連結成分分解
ACL|twosat|対応|two_sat|節の配列から割り当てを返す
ACL|maxflow|未提供|MaxFlow max_flow|最大流と最小カット
ACL|mincostflow|未提供|MinCostFlow min_cost_flow|最小費用流
ACL|convolution|未提供|convolution convolution_ll|畳み込み
ACL|modint|一部|ModInt inv|定数の法に対応。実行時の法を持つ型は未提供
ACL|math.pow_mod|対応|pow_mod|剰余付き累乗
ACL|math.inv_mod|代替|extended_gcd inv|実行時の法では拡張ユークリッド法を利用可能
ACL|math.crt|対応|crt|解なしは Option で表現
ACL|math.floor_sum|対応|floor_sum|負の係数も扱い Int128 の総和を返す
ACL|string.suffix_array|対応|suffix_array|接尾辞配列
ACL|string.lcp_array|対応|lcp_array|隣接する接尾辞の共通接頭辞長
ACL|string.z_algorithm|対応|z_algorithm|先頭との共通接頭辞長
Rust|checked arithmetic|対応|checked_add checked_sub checked_mul checked_div checked_rem checked_pow checked_neg checked_abs|商は床除算。最小値を -1 で割った余りは Some(0)
Rust|checked_shl / checked_shr|対応|checked_shl checked_shr|シフト量が負または幅以上なら None
Rust|leading_zeros|対応|leading_zeros|先頭のゼロの数
Rust|count_ones / trailing_zeros|対応|popcount trailing_zeros|Int と Int128 用
Rust|slice.windows|未提供|windows|重なりのある固定幅の部分列
Rust|slice.chunks|未提供|chunks|重ならない分割
Rust|slice.partition_point|代替|first_true|条件を反転した添字の述語で探索
Rust|slice.sort_by_key|対応|sort_by_key|キー指定の整列
Rust|slice.select_nth_unstable|代替|nth_element|指定順位の要素を確定
C++20|bit_width|対応|bit_width|2 の補数表現の幅。ゼロなら 0
C++20|lower_bound / upper_bound|対応|bisect_left bisect_right|ソート済み配列の挿入位置
C++20|equal_range|代替|bisect_left bisect_right|二つの境界の組
C++20|partition_point|代替|first_true|単調述語の境界
C++20|next_permutation / prev_permutation|対応|next_permutation prev_permutation|辞書順の次と前
C++20|partial_sort / nth_element|対応|partial_sort nth_element|部分整列と順位選択
C++20|merge|対応|merge_sorted|ソート済み配列の併合
C++20|set operations|対応|set_union set_intersection set_difference set_symmetric_difference|ソート済み配列の集合演算
C++20|rotate / partition|対応|rotate partition|回転と述語による分割
C++20|adjacent_difference / partial_sum|対応|adjacent_difference partial_sum|隣接差分と累積和"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    args = parser.parse_args()
    entries = json.loads(subprocess.check_output([args.rusk.resolve(), "doc", "--json"]))["entries"]
    names = {entry["name"] for entry in entries}
    output = ROOT / "target/library-comparison.tsv"
    output.parent.mkdir(exist_ok=True)
    with output.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow(["比較先", "機能", "判定", "関連する公開名", "備考"])
        for line in ROWS.splitlines():
            origin, feature, status, identifiers, note = line.split("|")
            keys = set(identifiers.split())
            absent = status == "未提供"
            changed = keys & names if absent else keys - names
            if changed:
                raise ValueError(f"Review {feature}: {sorted(changed)}")
            writer.writerow([origin, feature, status, "" if absent else identifiers, note])
    print(f"{len(entries)} declarations, {len(ROWS.splitlines())} comparisons: {output}")


if __name__ == "__main__":
    main()
