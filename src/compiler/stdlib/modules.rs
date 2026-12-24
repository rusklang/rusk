//! Bundled sources and visibility policy, in declaration order.
//! Keep the order stable: it determines source IDs and overload ordering.
use super::Module;
use crate::hooks;

macro_rules! module {
    ($path:literal $(, $helper:literal)*) => {
        Module {
            path: concat!("<stdlib/", $path, ">"),
            source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/lib/", $path)),
            private: &[$($helper),*],
            intrinsics: &[],
            opaque: &[],
            immutable: &[],
        }
    };
}

pub(super) const MODULES: &[Module] = &[
    module!("core/objects.rusk"),
    module!("core/output.rusk"),
    module!("core/input.rusk"),
    module!("core/iteration.rusk"),
    module!("core/sequence.rusk"),
    module!("core/sequence-edit.rusk"),
    module!("core/equality.rusk"),
    module!("core/default.rusk"),
    module!("core/arithmetic.rusk"),
    module!("core/overflow.rusk"),
    module!("core/logic.rusk"),
    module!("core/conversion.rusk"),
    module!("core/indexing.rusk"),
    Module {
        opaque: &["SumMonoid", "BinaryMonoid", "ActionMonoid"],
        ..module!("algebra/monoid.rusk")
    },
    Module {
        opaque: &["MinMonoid", "MaxMonoid", "ProdMonoid", "XorMonoid"],
        ..module!("algebra/range.rusk")
    },
    module!("core/int128.rusk"),
    module!(
        "core/float.rusk",
        "float_parse",
        "float_trunc",
        "float_order_key",
        "float_at_least_power",
        "float_from_decimal",
        "float_zeros",
        "float_prefix",
        "float_sign",
        "float_special",
        "float_interval",
        "float_round_up",
        "float_fixed_digits",
        "float_boundary",
        "float_within"
    ),
    Module {
        opaque: &["BigInt"],
        ..module!(
            "math/big-int.rusk",
            "big_trim",
            "big_scale_add",
            "big_compare",
            "big_order",
            "big_add",
            "big_subtract",
            "big_divmod",
            "big_to_wide",
            "big_twos",
            "big_bitwise",
            "big_shift"
        )
    },
    Module {
        intrinsics: &[hooks::COALESCE_TEST, hooks::COALESCE_VALUE, hooks::UNWRAP],
        ..module!("collections/option.rusk")
    },
    module!("collections/vec-comparison.rusk"),
    Module {
        opaque: &["Dict", "Set", "HashIter", "HashEntry"],
        ..module!(
            "collections/hash.rusk",
            "hash_combine",
            "hash_field",
            "hash_bucket",
            "hash_find",
            "hash_grow",
            "hash_put",
            "hash_relink",
            "hash_erase"
        )
    },
    module!("core/ordering.rusk", "ordering_rank", "compare_values"),
    Module {
        immutable: &["SequenceNode"],
        opaque: &["PersistentLazyFoldableDynamicSequence"],
        ..module!(
            "data_structures/persistent-lazy-foldable-dynamic-sequence.rusk",
            "avl_item",
            "avl_branch",
            "avl_build",
            "avl_flip",
            "avl_cover",
            "avl_side",
            "avl_child",
            "avl_balance",
            "avl_join",
            "avl_split",
            "avl_reverse",
            "avl_slice",
            "avl_apply",
            "avl_prod",
            "avl_append",
            "avl_index",
            "avl_write",
            "avl_erase"
        )
    },
    Module {
        opaque: &["PersistentFoldableDynamicSequence"],
        ..module!("data_structures/persistent-foldable-dynamic-sequence.rusk")
    },
    Module {
        opaque: &["PersistentDynamicSequence"],
        ..module!("data_structures/persistent-dynamic-sequence.rusk")
    },
    Module {
        opaque: &["LazyFoldableDynamicSequence"],
        ..module!("data_structures/lazy-foldable-dynamic-sequence.rusk")
    },
    Module {
        opaque: &["FoldableDynamicSequence"],
        ..module!("data_structures/foldable-dynamic-sequence.rusk")
    },
    Module {
        opaque: &["DynamicSequence"],
        ..module!("data_structures/dynamic-sequence.rusk")
    },
    Module {
        immutable: &["LazyArrayNode"],
        opaque: &["PersistentLazyFoldableArray"],
        ..module!(
            "data_structures/persistent-lazy-foldable-array.rusk",
            "pl_leaf",
            "pl_join",
            "pl_build",
            "pl_cover",
            "pl_child",
            "pl_set",
            "pl_apply",
            "pl_copy",
            "pl_prod",
            "pl_append",
            "pl_index"
        )
    },
    Module {
        opaque: &["SparseLazyFoldableArray"],
        ..module!("data_structures/sparse-lazy-foldable-array.rusk")
    },
    Module {
        immutable: &["PersistentFoldableArrayNode"],
        opaque: &["PersistentFoldableArray"],
        ..module!(
            "data_structures/persistent-foldable-array.rusk",
            "pf_leaf",
            "pf_branch",
            "pf_width",
            "pf_build",
            "pf_set",
            "pf_prod",
            "pf_append",
            "pf_copy",
            "pf_index"
        )
    },
    Module {
        opaque: &["SparseFoldableArray"],
        ..module!("data_structures/sparse-foldable-array.rusk")
    },
    Module {
        immutable: &["PersistentArray"],
        ..module!(
            "data_structures/persistent-array.rusk",
            "pa_leaf",
            "pa_join",
            "pa_build",
            "pa_index",
            "pa_update",
            "pa_copy",
            "pa_append"
        )
    },
    Module {
        opaque: &["SparseArray"],
        ..module!("data_structures/sparse-array.rusk")
    },
    module!("core/metadata.rusk"),
    Module {
        opaque: &[
            "Range",
            "RangeFrom",
            "RangeInclusive",
            "RangeIter",
            "ReverseRangeIter",
            "SteppedRange",
            "SteppedRangeIter",
        ],
        ..module!("iter/range.rusk", "slice_bounds", "copy_range")
    },
    Module {
        opaque: &["Iter", "SequenceIter", "ReverseVecIter", "ReverseStrIter"],
        ..module!(
            "iter/sequences.rusk",
            "sequence_iter",
            "__next_index__",
            "__prev_index__"
        )
    },
    Module {
        opaque: &["Enumerated", "Zipped", "Filtered", "Mapped"],
        ..module!("iter/adapters.rusk")
    },
    module!("collections/vector.rusk"),
    Module {
        opaque: &["ReadonlySlice"],
        ..module!(
            "collections/slice.rusk",
            "make_slice",
            "slice_index",
            "slice_store"
        )
    },
    Module {
        opaque: &["BitVec", "Bits", "BitVecIter", "BitsIter"],
        ..module!(
            "data_structures/bit-vector.rusk",
            "bit_trim",
            "bit_index",
            "bit_combine",
            "bit_unsigned_right",
            "bit_shift"
        )
    },
    Module {
        opaque: &["StaticArray", "StaticArrayIter", "Array"],
        ..module!("data_structures/array.rusk")
    },
    module!("collections/potential-union-find.rusk"),
    module!(
        "data_structures/potentialized-unionfind.rusk",
        "__potential_find__"
    ),
    module!("data_structures/unionfind.rusk"),
    Module {
        opaque: &["Compress"],
        ..module!("data_structures/compress.rusk", "compress_boundary")
    },
    Module {
        opaque: &["Deque", "DequeIter"],
        ..module!("data_structures/deque.rusk", "deque_index", "deque_grow")
    },
    Module {
        opaque: &["OrderedDict", "OrderedDictNode", "OrderedDictIter"],
        ..module!(
            "data_structures/ordered-dict.rusk",
            "ordered_height",
            "ordered_refresh",
            "ordered_rotate_left",
            "ordered_rotate_right",
            "ordered_balance",
            "ordered_put",
            "ordered_remove",
            "ordered_extreme",
            "ordered_find",
            "ordered_bound"
        )
    },
    Module {
        opaque: &["OrderedSet", "OrderedSetIter"],
        ..module!("data_structures/ordered-set.rusk")
    },
    Module {
        opaque: &["MultiSet", "MultiSetIter", "MultiSetBucket", "MultiSetSlot"],
        ..module!(
            "data_structures/multiset.rusk",
            "multiset_release",
            "multiset_bound_value"
        )
    },
    module!("data_structures/mex-update.rusk"),
    module!("data_structures/counter.rusk"),
    module!("data_structures/fenwick-tree.rusk"),
    module!(
        "data_structures/prefix-sum-2d.rusk",
        "__accumulate_grid__",
        "__check_rectangle__"
    ),
    Module {
        opaque: &["FoldableArray"],
        ..module!("data_structures/foldable-array.rusk", "foldable_index")
    },
    Module {
        opaque: &["LazyFoldableArray"],
        ..module!(
            "data_structures/lazy-foldable-array.rusk",
            "lf_apply_node",
            "lf_push",
            "lf_apply_range",
            "lf_prod",
            "lf_set",
            "lf_index",
            "lf_unpack"
        )
    },
    module!("data_structures/rollback-unionfind.rusk"),
    module!(
        "algorithms/aggregate.rusk",
        "sum_values",
        "extreme_index",
        "selected_item"
    ),
    module!(
        "data_structures/priority-queue.rusk",
        "__priority_queue_sift_down__"
    ),
    module!("algorithms/sequence.rusk"),
    module!("algorithms/search.rusk"),
    module!("algorithms/find.rusk"),
    module!("algorithms/scalar.rusk"),
    module!(
        "algorithms/selection.rusk",
        "selection_swap",
        "selection_sift",
        "selection_heap",
        "selection_set"
    ),
    module!("math/numeric.rusk"),
    Module {
        opaque: &["ModInt"],
        ..module!(
            "math/modular-arithmetic.rusk",
            "modular_add",
            "modular_multiply"
        )
    },
    module!("math/combinatorics.rusk"),
    module!(
        "graph/graph.rusk",
        "graph_add_edge",
        "graph_edge_at",
        "graph_endpoints"
    ),
    module!(
        "graph/general-graph.rusk",
        "graph_check_vertex",
        "graph_adjacency"
    ),
    module!(
        "graph/shortest-path.rusk",
        "__graph_distance_before__",
        "__dijkstra_rows__"
    ),
    module!(
        "graph/lca.rusk",
        "__tree_lift__",
        "__tree_walk__",
        "__tree_diameter__"
    ),
    module!("graph/tree.rusk"),
    module!("graph/rooted-tree.rusk"),
    module!("graph/rerooting-dp.rusk", "__rerooting_dp__"),
    module!("graph/grid-graph.rusk", "grid_visit"),
    module!("dp/longest-common-subsequence.rusk"),
    module!("algorithms/int-order.rusk", "int_merge_sort", "int_bisect"),
    module!(
        "algorithms/permutation.rusk",
        "permutation_before",
        "permutation_sift",
        "advance_permutation"
    ),
    module!("math/number-theory.rusk", "__extended_gcd__"),
    module!("math/prime-sieve.rusk"),
    module!("dp/longest-increasing-subsequence.rusk", "lis_tails"),
    module!("string/z-algorithm.rusk"),
    module!(
        "string/suffix-array.rusk",
        "suffix_tail_rank",
        "suffix_order",
        "suffix_lcp"
    ),
];
