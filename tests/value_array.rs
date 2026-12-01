mod support;

use support::{Case, optimization_options};

#[test]
fn value_arrays_copy_items_and_intarray_is_a_compatible_alias() {
    let case = Case::new(
        r#"
struct Entry { value: Int; }
let original := Entry { value: 3 };
let values := ValueArray(2, original);
original.value = 8;
let item := values.get(0);
item.value = 9;
wt values[0].value, values[-1].value;
values[0] := Entry { value: 4 };
values.push_back(original);
let erased := values.pop_back();
for entry in values { wt entry.value; entry.value = 99; }
let detached = values;
values.set(1, original);
original.value = 10;
wt values[-1].value, detached[-1].value, erased.value;
let numbers: IntArray := ValueArray::<Int>([1, 2, 3]);
let alias: ValueArray<Int> := numbers;
let before := alias.get(1);
alias[1] := 9;
numbers.resize(4, 0);
wt before, alias[1], numbers;
let empty := ValueArray::<Str>();
wt empty.is_empty();
"#,
    );
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"3 3\n4\n3\n8 3 8\n2 9 1 9 3 0\nYes\n");
    }
}

#[test]
fn value_array_indices_return_readonly_copies() {
    let output = Case::new(r#"let values := ValueArray(["a"]); values[0] = "b";"#).compile();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("readonly"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn value_arrays_preserve_custom_element_copy_operations() {
    let case = Case::new(
        r#"
struct Score { value: Int; }
fn __copy__(x: Score) -> Score { return Score { value: x.value + 1 }; }
let scores := ValueArray(2, Score { value: 3 });
wt scores.get(0).value;
let detached = scores;
wt detached[0].value, scores.pop_back().value;

struct Alias { value: Int; }
fn __copy__(x: Alias) -> Alias { return x; }
let original := Alias { value: 1 };
let aliases := ValueArray([original]);
let alias := aliases.get(0);
original.value = 7;
wt alias.value, aliases[-1].value;

struct Node { children: ValueArray<Node>; }
let root := Node { children: ValueArray::<Node>() };
wt root.children.len();
"#,
    );
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert!(output.status.success());
        assert_eq!(output.stdout, b"5\n6 4\n7 7\n0\n");
    }
}

#[test]
fn integer_trees_accept_value_storage_and_match_shared_storage() {
    let case = Case::new(
        r#"
fn sum(a: Int, b: Int) -> Int { return a + b; }
fn add_to_sum(a: Int, v: Int, n: Int) -> Int { return v + a*n; }
let input := ValueArray([1, 2, 3, 4, 5, 6, 7]);
let point := SegTree(input, 0, sum);
let plain := SegTree([1, 2, 3, 4, 5, 6, 7], 0, sum);
let lazy := LazySegTree(input, 0, 0, sum, add_to_sum, sum);
let shared := LazySegTree([1, 2, 3, 4, 5, 6, 7], 0, 0, sum, add_to_sum, sum);
input.set(0, 99);
wt point.get(0), lazy.get(0);
rep step, 24 {
    let start := step % 7;
    let end := min(7, start + step % 4 + 1);
    point.set(start, step % 9);
    plain.set(start, step % 9);
    lazy.apply_range(start, end, step % 6 - 2);
    shared.apply_range(start, end, step % 6 - 2);
    if step % 3 == 0 {
        lazy.set(start, step);
        shared.set(start, step);
    }
    rep l, 8 {
        assert(point.max_right(l, (v: Int) => v <= 12) == plain.max_right(l, (v: Int) => v <= 12));
        assert(point.min_left(l, (v: Int) => v <= 14) == plain.min_left(l, (v: Int) => v <= 14));
        rep r, l, 8 {
            assert(point.prod(l, r) == plain.prod(l, r));
            assert(lazy.prod(l, r) == shared.prod(l, r));
        }
    }
}
wt "ok";
"#,
    );
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"1 1\nok\n");
    }
}

#[test]
fn value_trees_support_scalar_and_record_elements_and_actions() {
    let case = Case::new(
        r#"
type Mint = ModInt998244353;
struct Action { scale: Mint; shift: Mint; }
fn sum(a: Mint, b: Mint) -> Mint { return a + b; }
fn map(f: Action, total: Mint, length: Int) -> Mint {
    return f.scale * total + f.shift * ModInt998244353(length);
}
fn compose(f: Action, g: Action) -> Action {
    return Action { scale: f.scale * g.scale, shift: f.scale * g.shift + f.shift };
}
fn update_copy(f: Action) -> Mint {
    f.shift += ModInt998244353(10);
    return f.shift + ModInt998244353(0);
}
fn retain_field(f: Action) -> Mint {
    return f.shift;
}
let input := ValueArray([ModInt998244353(1), ModInt998244353(2), ModInt998244353(3), ModInt998244353(4)]);
let zero := ModInt998244353(0);
let identity := Action { scale: ModInt998244353(1), shift: zero };
let lazy := LazySegTree(input, zero, identity, sum, map, compose);
let point := SegTree(input, zero, sum);
let record := SegTree(ValueArray(3, identity), identity, compose);
let effect := Action { scale: ModInt998244353(2), shift: ModInt998244353(1) };
lazy.apply_range(1, 4, effect);
record.set(1, effect);
let saved := lazy.get(2);
lazy.set(2, ModInt998244353(10));
point.set(3, ModInt998244353(7));
let combined := record.prod(0, 3);
wt saved.value(), lazy.prod(0, 4).value(), lazy.prod(1, 3).value();
wt point.get(3).value(), point.prod(0, 4).value(), combined.scale.value(), combined.shift.value();
wt point.max_right(0, (x: Mint) => x.value() <= 6), point.min_left(4, (x: Mint) => x.value() <= 10);
let tags := ValueArray(1, effect);
let changed := update_copy(tags.get(0));
let held := retain_field(tags.get(0));
held += ModInt998244353(2);
wt changed.value(), held.value(), tags[0].shift.value();
"#,
    );
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert!(output.status.success());
        assert_eq!(output.stdout, b"7 25 15\n7 13 2 1\n3 2\n11 3 1\n");
        if options.is_empty() && std::env::var_os("RUSK_TEST_NO_OPT").is_none() {
            let cpp = std::fs::read_to_string(case.0.join("main.cpp")).unwrap();
            assert!(cpp.contains("=RuskPackedValueArray<RuskRecord"));
            assert!(cpp.contains("=RuskPackedValueArray<RuskModInt<998244353>"));
            assert!(cpp.contains("=RuskPackedValueArray<bool,"));
            assert!(cpp.contains("->set_value(checked_index("));
            assert!(cpp.contains("->at(checked_index("));
            assert!(cpp.contains("::Borrowed{"));
        }
    }
}

#[test]
fn int_lazy_segtree_preserves_callback_updates_and_returned_aliases() {
    let case = Case::new(
        r#"
fn sum(a: Int, b: Int) -> Int { return a + b; }
fn add_to_sum(a: Int, v: Int, n: Int) -> Int { return v + a*n; }
let shared := 0;
let merge := (a: Int, b: Int) => if a == 0 && b == 0 { shared } else { a + b };
let pure_tree := LazySegTree(ValueArray(3, 0), 0, 0, merge, add_to_sum, sum);
let held := pure_tree.prod(0, 3);
shared = 7;
wt held;

let calls := 0;
let mapping := (delta: Int, previous: Int, length: Int) => {
    calls += 1;
    previous += delta * length;
    length += 1;
    previous
};
let mutating_tree := LazySegTree(ValueArray(4, 0), 0, 0, sum, mapping, sum);
mutating_tree.apply_range(0, 4, 1);
wt calls, mutating_tree.prod(0, 4);
wt mutating_tree.prod(0, 2), mutating_tree.prod(2, 4), calls;
"#,
    );
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"7\n1 4\n2 3 3\n");
    }
}

#[test]
fn int_lazy_segtree_invalid_ranges_keep_the_call_location() {
    let case = Case::new(
        r#"
fn sum(a: Int, b: Int) -> Int { return a + b; }
fn mapping(a: Int, v: Int, n: Int) -> Int { return v + a*n; }
let tree := LazySegTree(ValueArray(2, 0), 0, 0, sum, mapping, sum);
wt "before";
tree.apply_range(0, 3, 2);
"#,
    );
    let mut previous = None;
    for options in optimization_options() {
        let output = case.run_with_options("", options);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(output.stdout, b"before\n");
        let expected = format!(
            "{}:6:6: assertion failed\n",
            case.0.join("main.rusk").display()
        );
        assert_eq!(output.stderr, expected.as_bytes());
        if let Some(previous) = previous {
            assert_eq!(output.stderr, previous);
        }
        previous = Some(output.stderr);
    }
}
