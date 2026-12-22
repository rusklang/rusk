"""Audit declaration contracts and compiler protocols against the native catalog."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]

# Constraints belong to operations, not to the mere presence of a type parameter.
# These notes describe the family. The guide supplies per-overload preconditions.
FAMILIES = {
    "algorithms/aggregate": "sum は加算、初期値省略時は T()。極値は全順序または before(T,T) -> Bool。source 版は反復可能。",
    "algorithms/find": "探索は要素と対象の等値比較。",
    "algorithms/int-order": "整列・二分探索は全順序。比較関数版は before、キー版はキーの全順序。unique は等値、reverse は交換のみ。",
    "algorithms/permutation": "順列の前後移動は全順序または比較関数。argsort は三方比較。同順位では添字順。反転は交換のみ。",
    "algorithms/search": "述語 Int -> Bool は探索範囲で偽から真に単調。",
    "algorithms/selection": "選択・併合は全順序。partition は要素に対する述語。rotate は交換のみ。",
    "algorithms/sequence": "反復可能。all/any は述語、fold/scan は (累積値, 要素) -> 累積値。",
    "collections/hash": "キー探索には等値と整合するハッシュ。hash はハッシュのみ。Dict の添字読み取りは不在なら V() を挿入。get は挿入しない。",
    "collections/slice": "所有元をコピー。区間検査に len、要素の読み取りに添字が必要。",
    "collections/vec-comparison": "contains は等値比較。",
    "collections/vector": "長さ変更時の追加分は指定値のコピー。",
    "core/builtins": "try_read は対象型の読み取り。Option の構築と判定、Vec の長さ検査は要素の順序を要求しない。",
    "core/objects": "copy は __copy__ の解決と組み込みのコピー規則に従う。",
    "core/ordering": "要素順序を列の比較に利用。",
    "data_structures/array": "長さ N は型の一部。要素列または反復する値を指定。",
    "data_structures/bit-vector": "Bits の長さ N は整数定数。",
    "data_structures/compress": "座標の順序と等値の整合性。",
    "data_structures/counter": "キーの全順序。頻度の同順位をキーで比較。",
    "data_structures/deque": "格納・取り出しには値のコピー。要素の順序は不要。",
    "data_structures/fenwick-tree": "更新と接頭辞は加算と零元。区間差には減算。可換性を前提とする。",
    "data_structures/lazy-segtree": "集約モノイドと作用。mapping(作用, 集約値, 長さ)、composition(新, 旧)。get/prod も ref。",
    "data_structures/multiset": "順序付きキー。等価なキーの重複を管理。",
    "data_structures/ordered-dict": "キーの全順序。値の大小は比較しない。",
    "data_structures/ordered-set": "キーの全順序。",
    "data_structures/persistent-segtree": "集約モノイド。updated は元の版を保持。",
    "data_structures/potentialized-unionfind": "群の積・単位元・逆元。制約の整合判定には等値。",
    "data_structures/prefix-sum-2d": "加算と減算が整合する可換群。",
    "data_structures/priority-queue": "優先度を決める比較関数 (T,T) -> Bool。",
    "data_structures/segtree": "集約モノイド。境界探索の述語は単位元で真、区間を伸ばすと真から偽に単調。",
    "data_structures/sum-segtree": "加算と零元。",
    "dp/longest-increasing-subsequence": "要素の順序と二分探索。",
    "graph/rerooting-dp": "辺の集約モノイド、辺を渡す変換、頂点での変換。",
    "iter/adapters": "反復可能。map は T -> R、filter は T -> Bool、zip は両入力に反復を要求。",
    "iter/sequences": "反復状態と要素型。逆順走査では末尾から読み取る。",
    "math/combinatorics": "法 P は素数の整数定数。前計算の上限は P 未満。",
    "math/modular-arithmetic": "法は整数定数。逆元を求める値は法と互いに素。",
    "math/numeric": "partial_sum は加算、adjacent_difference は減算、inner_product は乗算と加算。",
}

PROTOCOLS = {
    "入出力": "read write",
    "反復・範囲": "iter iter_has_next iter_next enumerate range",
    "コピー・代入・添字": "copy assign getitem setitem",
    "比較・ハッシュ": "cmp eq ne lt le gt ge hash",
    "条件・値の取り出し": "bool not coalesce_test coalesce_value unwrap",
    "単項・二項演算": "pos neg bitnot add sub mul div mod pow bitand bitor bitxor shl shr min max",
    "処理系内部": ("check_hash_key compiler_version compiler_source_url compiler_revision compiler_modified "
                   "float_bits float_from_bits float_from_integer overflowing_add overflowing_sub "
                   "overflowing_mul popcount trailing_zeros leading_zeros require"),
}


def protocol_index():
    index = {f"__{key}__": group for group, names in PROTOCOLS.items() for key in names.split()}
    for op in "add sub mul div mod pow bitand bitor bitxor shl shr min max".split():
        index[f"__i{op}__"] = "複合代入"
    return index


def audit(binary):
    data = subprocess.check_output([binary, "doc", "--all", "--json"], cwd=ROOT)
    entries = json.loads(data)["entries"]
    guides = {}
    for guide in json.loads((ROOT / "lib/api-guide.json").read_text()):
        for signature in guide["signatures"]:
            if signature in guides or not guide["cost"] or not guide["requires"]:
                raise ValueError(signature)
            guides[signature] = guide
    protocols = protocol_index()
    compiler_names = set()
    names = re.compile(r'"(__[a-z_]+__)"')
    for path in (ROOT / "src").rglob("*.rs"):
        relative = path.relative_to(ROOT / "src")
        if relative.parts[0] in ("hir", "syntax", "hooks.rs"):
            for name in names.findall(path.read_text()):
                compiler_names.add(name)
                if name not in protocols:
                    raise ValueError(f"unclassified compiler hook {name} in {relative}")
    stale = {name for name, group in protocols.items()
             if group != "複合代入" and name not in compiler_names}
    if stale:
        raise ValueError(f"missing hook references: {sorted(stale)}")
    families = set()
    public, internal = [], []
    for entry in entries:
        name = entry["name"]
        if entry["internal"]:
            if name.startswith("__") and name.endswith("__"):
                internal.append({"signature": entry["signature"], "file": entry["file"],
                                 "name": name, "id": entry["id"],
                                 "role": protocols.get(name, "ライブラリ補助関数")})
            continue
        key = entry["signature"]
        if entry["owner"]:
            key = entry["owner"] + "::" + key
        guide = guides.pop(key)
        module = entry["file"].removeprefix("<stdlib/").split(".rusk")[0]
        if entry["type_parameters"]:
            families.add(module)
        public.append({
            "id": entry["id"], "signature": key, "module": module, "kind": entry["kind"],
            "arguments": {p["name"]: "ref" if p["by_ref"] else "copy" for p in entry["parameters"]},
            "requires": guide["requires"], "cost": guide["cost"],
            "generic_family": module if entry["type_parameters"] else None,
        })
    if len({e["id"] for e in public}) != len(public):
        raise ValueError("duplicate public API id")
    if guides or families != FAMILIES.keys():
        raise ValueError((guides.keys(), families ^ FAMILIES.keys()))
    return {"public": public, "generic_families": FAMILIES, "protocols": protocols,
            "internal_declarations": internal}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rusk", type=Path, default=ROOT / "target/release/rusk")
    parser.add_argument("--report", type=Path, default=ROOT / "target/api-contracts.json")
    args = parser.parse_args()
    report = audit(args.rusk.resolve())
    args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    print(len(report["public"]), "public entries", dict(Counter(e["kind"] for e in report["public"])))
    print(len(FAMILIES), "generic modules,", len(report["internal_declarations"]), "internal declarations")


if __name__ == "__main__":
    main()
