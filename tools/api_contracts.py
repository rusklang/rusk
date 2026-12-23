"""Audit declaration contracts and compiler protocols against the native catalog."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]

# Constraints belong to operations, not to the mere presence of a type parameter.
# These notes describe the family. The guide supplies per-overload preconditions.
FAMILIES = {
    "algorithms/aggregate": "sum は加算、初期値省略時は Default。極値は全順序または before(T,T) -> Bool。source 版は反復可能。",
    "algorithms/find": "探索は要素と対象の等値比較。",
    "algorithms/int-order": "整列は全順序、二分探索は PartialOrd。比較関数版は before、キー版はキーの全順序。unique は等値、reverse は交換のみ。",
    "algorithms/permutation": "順列の前後移動は全順序または比較関数。argsort は三方比較。同順位では添字順。反転は交換のみ。",
    "algorithms/search": "述語 Int -> Bool は探索範囲で偽から真に単調。",
    "algorithms/selection": "選択・併合は全順序。partition は要素に対する述語。rotate は交換のみ。",
    "algorithms/sequence": "反復可能。all/any は述語、fold/scan は (累積値, 要素) -> 累積値。reduce は (要素, 要素) -> 要素。",
    "collections/hash": "キー探索には等値と整合するハッシュ。hash はハッシュのみ。Dict の添字読み取りは不在なら V::default() を挿入。get は挿入しない。",
    "collections/slice": "所有元をコピー。区間検査に len、要素の読み取りに添字が必要。",
    "collections/vec-comparison": "contains は等値比較。",
    "collections/vector": "長さ変更時の追加分は指定値のコピー。",
    "core/builtins": "try_read は対象型の読み取り。Option の構築と判定、Vec の長さ検査は要素の順序を要求しない。",
    "core/arithmetic": "二項演算と複合代入は右辺の型を指定。演算結果は関連型 Output。",
    "core/conversion": "Into の型引数は変換先、From の型引数は変換元。",
    "core/default": "初期値を生成する要素に Default が必要。",
    "core/equality": "要素の PartialEq と Eq に応じて列の等値比較を提供。",
    "core/sequence": "HasLen と Sequence で読み取り、SequenceMut と PersistentSequence で更新方式を指定。",
    "core/sequence-edit": "区間の切り出しと連結、挿入・削除・反転の更新方式を指定。",
    "algebra/range": "最小・最大は全順序、積と排他的論理和は結合的な演算と単位元、最大公約数は非負の Int。",
    "algebra/monoid": "集約値 Value の結合と単位元、作用素 Action の合成順序と恒等作用を定義。",
    "core/indexing": "読み取りの副作用と書き込みの有無に応じて Index・IndexMut・IndexSet を指定。",
    "core/logic": "空かどうかによる真偽判定は要素の Truth を要求しない。",
    "core/output": "要素を順に出力するには各要素の Writable が必要。",
    "core/objects": "明示的な copy は Copy を要求。通常の引数渡しは値のコピー。関数値の呼び出しには Callable を要求。",
    "core/ordering": "要素順序を列の比較に利用。",
    "data_structures/array": "StaticArray は型で、Array は構築時に長さを固定。要素列または反復する値を指定。",
    "data_structures/bit-vector": "Bits の長さ N は整数定数。",
    "data_structures/compress": "座標の順序と等値の整合性。",
    "data_structures/counter": "キーの全順序。頻度の同順位をキーで比較。",
    "data_structures/deque": "格納・取り出しには値のコピー。要素の順序は不要。",
    "data_structures/fenwick-tree": "更新と接頭辞は加算と零元。区間差には減算。可換性を前提とする。",
    "data_structures/lazy-foldable-array": "集約モノイドと作用。mapping(作用, 集約値, 長さ)、composition(新, 旧)。読み取りは値渡し。",
    "data_structures/multiset": "順序付きキー。等価なキーの重複を管理。",
    "data_structures/ordered-dict": "キーの全順序。値の大小は比較しない。",
    "data_structures/ordered-set": "キーの全順序。",
    "data_structures/sparse-array": "長さと初期値を指定。未更新の区間を共有。",
    "data_structures/persistent-array": "要素列または長さと初期値を指定。set と区間コピーは旧版を保持。",
    "data_structures/persistent-lazy-foldable-array": "作用素付きモノイド。apply、set、区間コピーは旧版を保持。",
    "data_structures/sparse-lazy-foldable-array": "作用素付きモノイドと長さ、初期値を指定。",
    "data_structures/dynamic-sequence": "要素型に Default は不要。元の列を更新。",
    "data_structures/foldable-dynamic-sequence": "モノイド。元の列を更新。",
    "data_structures/lazy-foldable-dynamic-sequence": "作用素付きモノイド。元の列を更新。",
    "data_structures/persistent-dynamic-sequence": "要素型に Default は不要。更新で新版を返す。",
    "data_structures/persistent-foldable-dynamic-sequence": "モノイド。更新で新版を返す。",
    "data_structures/persistent-lazy-foldable-dynamic-sequence": "作用素付きモノイド。更新で新版を返す。",
    "data_structures/persistent-foldable-array": "集約モノイド。set と区間コピーは元の版を保持。",
    "data_structures/sparse-foldable-array": "集約モノイドと未更新位置の初期値を指定。",
    "data_structures/potentialized-unionfind": "群の積・単位元・逆元。制約の整合判定には等値。",
    "data_structures/prefix-sum-2d": "加算と減算が整合する可換群。",
    "data_structures/priority-queue": "優先度を決める比較関数 (T,T) -> Bool。",
    "data_structures/foldable-array": "集約モノイド。境界探索の述語は単位元で真、区間を伸ばすと真から偽に単調。",
    "dp/longest-increasing-subsequence": "要素の順序と二分探索。",
    "graph/rerooting-dp": "辺の集約モノイド、辺を渡す変換、頂点での変換。",
    "iter/adapters": "反復可能。map は T -> R、filter は T -> Bool、zip は両入力に反復を要求。",
    "iter/range": "半開区間または閉区間で列の要素をコピーする。",
    "iter/sequences": "反復状態と要素型。逆順走査では末尾から読み取る。",
    "math/combinatorics": "法 P は素数の整数定数。前計算の上限は P 未満。",
    "math/modular-arithmetic": "法は整数定数。逆元を求める値は法と互いに素。",
    "math/numeric": "partial_sum は加算、adjacent_difference は減算、inner_product は乗算と加算。",
}

PROTOCOLS = {
    "反復・範囲": "range range_from range_inclusive",
    "値の取り出し": "coalesce_test coalesce_value unwrap",
    "処理系内部": ("compiler_version compiler_source_url compiler_revision compiler_modified "
                   "float_bits float_from_bits float_from_integer overflowing_add overflowing_sub "
                   "overflowing_mul popcount trailing_zeros leading_zeros require"),
}


TRAITS = {
    "入力": "Readable",
    "区間集約": "Monoid ActedMonoid Foldable LazyFoldable PersistentLazyFoldable",
    "列": "HasLen Sequence SequenceMut PersistentSequence SplitSequence Editable PersistentEditable",
    "反復": "Iterator IntoIterator IntoIteratorMut",
    "関数呼び出し": "Callable",
    "出力": "Writable WritableMut",
    "既定値・コピー・代入": "Default Copy Assign",
    "比較・ハッシュ": "PartialEq Eq PartialOrd Ord Hash",
    "条件・否定": "Truth Not",
    "変換": "Into From",
    "添字": "Index IndexMut IndexSet",
    "単項演算": "Pos Neg BitNot",
    "二項演算": "Add Sub Mul Div Rem Pow Shl Shr BitAnd BitOr BitXor Min Max",
}


def trait_index():
    index = {name: group for group, names in TRAITS.items() for name in names.split()}
    for name in TRAITS["二項演算"].split():
        index[name + "Assign"] = "複合代入"
    return index


def check_sequence_algorithms(entries):
    """Guard the minimal receiver bound even if examples only exercise Vec."""
    groups = {
        "S: SequenceMut<T>": (
            "sort sort_by_comp sort_by_key reverse reverse_range rotate partition partial_sort "
            "nth_element next_permutation prev_permutation next_permutation_by_comp prev_permutation_by_comp"
        ),
        "S: Sequence<Item = T>": (
            "sorted inversion_number argsort bisect_left bisect_right permutations "
            "find contains partial_sum adjacent_difference"
        ),
        "S: Sequence<Item = Int>": "inverse_permutation",
        "L: Sequence<Item = T>, R: Sequence<Item = T>": (
            "merge_sorted set_union set_intersection set_difference set_symmetric_difference inner_product"
        ),
    }
    signatures = {e["signature"] for e in entries if not e["internal"] and e["kind"] == "function"}
    for bound, names in groups.items():
        for name in names.split():
            prefix = f"fn {name}<{bound}"
            if not any(sig.startswith(prefix) for sig in signatures):
                raise ValueError(f"{name}: expected {bound}")


def sequence_contracts(entries):
    """Check public impls, including negative requirements for immutable types."""
    check_sequence_algorithms(entries)
    required = defaultdict(set)
    for name in ("Str Dict Set Compress Counter MultiSet OrderedDict OrderedSet "
                 "PriorityQueue Graph Tree").split():
        required[name].add("HasLen")
    for name in "Vec StaticArray Deque Slice ReadonlySlice BitVec Bits".split():
        required[name].update(("HasLen", "Sequence", "IntoIterator"))
        if name != "ReadonlySlice":
            required[name].add("SequenceMut")
    for persistent in ("", "Persistent"):
        for prefix, kind in (("", "Array"), ("Sparse", "Array"), ("", "DynamicSequence")):
            for fold in ("", "Foldable", "LazyFoldable"):
                # Persistent arrays share the same type for dense and sparse construction.
                name = persistent + ("" if persistent else prefix) + fold + kind
                traits = required[name]
                traits.update(("HasLen", "Sequence", "IntoIterator"))
                traits.add("PersistentSequence" if persistent else "SequenceMut")
                if kind == "DynamicSequence":
                    traits.update(("SplitSequence", persistent + "Editable"))
                if fold:
                    traits.add("Foldable")
                if fold == "LazyFoldable":
                    traits.add(persistent + fold)
    actual = defaultdict(set)
    for entry in entries:
        if entry["internal"]:
            continue
        if entry["kind"] == "impl":
            # Parse the trait head after any bounded impl parameters.
            head, sep, _ = entry["signature"].partition(" for ")
            if sep:
                trait = head.rsplit("> ", 1)[-1].removeprefix("impl ").split("<")[0]
                actual[entry["name"]].add(trait)
        elif entry["kind"] == "function" and entry["name"] == "len":
            owner = entry["parameters"][0]["type"].split("<")[0]
            required[owner].add("HasLen")
    tracked = set().union(*required.values()) - {"IntoIterator"}
    for name, traits in actual.items():
        if "Sequence" in traits:
            required[name].update(("HasLen", "IntoIterator"))
    for name, traits in required.items():
        missing = traits - actual[name]
        extra = (actual[name] & tracked) - traits
        if missing or extra:
            raise ValueError(f"{name}: missing {sorted(missing)}, unexpected {sorted(extra)}")
    return {name: sorted(traits) for name, traits in sorted(required.items())}


def audit(binary):
    data = subprocess.check_output([binary, "doc", "--all", "--json"], cwd=ROOT)
    entries = json.loads(data)["entries"]
    guides = {}
    for guide in json.loads((ROOT / "lib/api-guide.json").read_text()):
        for signature in guide["signatures"]:
            if signature in guides or not guide["cost"] or not guide["requires"]:
                raise ValueError(signature)
            guides[signature] = guide
    traits = trait_index()
    declared = {e["name"] for e in entries if e["kind"] == "trait" and not e["internal"]}
    if declared != traits.keys():
        raise ValueError(f"trait catalog mismatch: {sorted(declared ^ traits.keys())}")
    protocols = {f"__{key}__": group for group, names in PROTOCOLS.items() for key in names.split()}
    compiler_names = set()
    names = re.compile(r'"(__[a-z_]+__)"')
    for path in (ROOT / "src").rglob("*.rs"):
        relative = path.relative_to(ROOT / "src")
        if relative.parts[0] in ("hir", "syntax", "hooks.rs"):
            for name in names.findall(path.read_text()):
                compiler_names.add(name)
                if name not in protocols:
                    raise ValueError(f"unclassified compiler hook {name} in {relative}")
    stale = protocols.keys() - compiler_names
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
    return {"sequence_contracts": sequence_contracts(entries), "public": public, "generic_families": FAMILIES, "protocols": protocols, "traits": traits,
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
