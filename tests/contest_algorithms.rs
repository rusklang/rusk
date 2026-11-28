mod support;
use support::{Case, assert_output};

#[test]
fn shortest_paths_distinguish_weights_and_restore_reachable_vertices() {
    assert_output(
        r#"
let graph := Graph(6, [(0,1,1),(0,2,0),(2,1,0),(1,3,1),(2,3,1),(3,4,0),(2,4,1),(2,0,0)], directed: true);
let unweighted := bfs(graph, 0);
let binary := zero_one_bfs(graph, 0);
let weighted := shortest_path_dijkstra(graph, 0);
wt unweighted.path(1)?!, unweighted.distance(4)?!;
wt binary.path(1)?!, binary.distance(4)?!;
wt binary.path(0)?!, binary.path(5).is_none(), binary.distance(5).is_none();
wt weighted.distances() == binary.distances(), weighted.distances() == dijkstra(graph, 0);
let detached := binary.path(1)?!;
detached[0] = 5;
wt binary.path(1)?!;
let long := Graph(3, [(0,1,9223372036854775807),(1,2,9223372036854775807)]);
wt shortest_path_dijkstra(long, 0).distance(2)?!;
"#,
        "",
        "0 1 2\n0 2 1 1\n0 Yes Yes\nYes Yes\n0 2 1\n18446744073709551614\n",
    );
}

#[test]
fn lis_and_inversions_handle_duplicates_and_empty_sequences() {
    assert_output(
        r#"
let a := [3, 1, 2, 2, 4, 3];
wt longest_increasing_subsequence(a), longest_increasing_subsequence(a, strict: false);
wt longest_increasing_subsequence_lengths(a);
wt longest_increasing_subsequence_restore(a);
wt longest_increasing_subsequence_restore(a, strict: false);
wt inversion_number(a), inversion_number(["z","a","a"]);
let empty: Vec<Int> := [];
wt longest_increasing_subsequence(empty), longest_increasing_subsequence_restore(empty).len(), inversion_number(empty);
"#,
        "",
        "3 4\n1 1 2 2 3 3\n1 3 5\n1 2 3 5\n4 2\n0 0 0\n",
    );
}

#[test]
fn rectangular_queries_and_updates_preserve_snapshots_and_empty_ranges() {
    assert_output(
        r#"
let grid := [[1,2,3],[4,5,6]];
let prefix := PrefixSum2D(grid);
grid[0][1] = -100;
wt prefix.prod(0,0,2,3), prefix.prod(0,1,2,3), prefix.prod(1,3,2,3);
let empty: Vec<Vec<Int>> := [];
let no_columns: Vec<Vec<Int>> := [[],[]];
wt PrefixSum2D(empty).prod(0,0,0,0), PrefixSum2D(no_columns,0).prod(0,0,2,0);
let imos := Imos2D(3,4);
imos.add(0,1,2,4,2);
imos.add(1,0,3,2,-1);
imos.add(2,0,2,4,9223372036854775807);
let first := imos.build();
wt first[0], first[1], first[2];
imos.add(0,0,3,4,1);
wt first[0][0], imos.build()[0][0], Imos2D(2,0).build().len();
let boundary := Imos2D(1,1);
boundary.add(0,0,1,1,-9223372036854775808);
let empty_rows := Imos2D(0,3);
empty_rows.add(0,0,0,3,1);
wt boundary.build()[0][0], empty_rows.build().len();
let modular := PrefixSum2D([[ModInt::<7>(6),ModInt::<7>(3)]],ModInt::<7>());
wt modular.prod(0,0,1,2);
"#,
        "",
        "21 16 0\n0 0\n0 2 2 2 -1 1 2 2 -1 -1 0 0\n0 1 2\n-9223372036854775808 0\n2\n",
    );
}

#[test]
fn tree_queries_support_ancestors_weighted_distances_and_diameter_paths() {
    assert_output(
        r#"
let tree := Tree(Graph(5, [(1,0,4),(1,2,3),(3,1,2),(3,4,7)]));
let queries := Lca(tree, 0);
let unweighted := Lca(RootedTree(tree, 0));
wt queries.lca(2,4), queries.ancestor(4,2)?!, queries.ancestor(4,0)?!, queries.ancestor(4,4).is_none();
wt queries.distance(2,4), queries.distance(0,4), unweighted.distance(2,4);
let (length, vertices) := tree_diameter_path(tree);
wt length, vertices, tree_diameter(tree, weighted: false);
let single := Tree(Graph(1));
let (single_length, single_vertices) := tree_diameter_path(single);
wt Lca(single,0).ancestor(0,0)?!, single_length, single_vertices;
let negative := Tree(Graph(3,[(0,1,-4),(1,2,7)]));
wt Lca(negative,0).distance(0,2), tree_diameter(negative,weighted:false);
"#,
        "",
        "1 1 4 Yes\n12 13 3\n13 4 3 1 0 3\n0 0 0\n3 2\n",
    );
}

#[test]
fn potentials_preserve_direction_when_components_swap_and_compress() {
    assert_output(
        r#"
let uf := PotentializedUnionFind(5, 0, (a:Int,b:Int)=>a+b, (x:Int)=>-x);
wt uf.diff(0,4).is_none(), uf.unite(0,1,4), uf.unite(2,3,1);
wt uf.constrain(1,2,-2) == PotentialMerge::Merged, uf.size(3), uf.diff(0,3)?!, uf.diff(3,0)?!;
wt uf.constrain(0,3,3) == PotentialMerge::AlreadyConsistent, uf.constrain(0,3,4) == PotentialMerge::Contradiction;
wt uf.diff(0,3)?!, uf.same(1,4);
fn compose(a:Vec<Int>,b:Vec<Int>)->Vec<Int> {
    return [copy(a[b[0]]),copy(a[b[1]]),copy(a[b[2]])];
}
fn inverse(a:Vec<Int>)->Vec<Int> {
    return inverse_permutation(a);
}
let permutations := PotentializedUnionFind(3,[0,1,2],compose,inverse);
assert(permutations.unite(1,2,[0,2,1]));
assert(permutations.unite(0,1,[1,0,2]));
wt permutations.diff(0,2)?!, permutations.diff(2,0)?!;
"#,
        "",
        "Yes Yes Yes\nYes 4 3 -3\nYes Yes\n3 No\n1 2 0 2 0 1\n",
    );
}

#[test]
fn counter_and_mex_preserve_ties_totals_copies_and_out_of_range_values() {
    assert_output(
        r#"
let counts := Counter(["b","a","b","a","c"]);
wt counts.mode()?!, counts.total(), counts.len(), counts.get("x");
wt counts.lower_bound("a")?!, counts.upper_bound("a")?!, counts.upper_bound("c").is_none();
counts.inc("b");counts.dec("c");
wt counts.most_common(), counts.most_common(1), counts.most_common(0).len();
let detached = counts;
let amount := 4;
detached.set("a",amount);amount = 9;
wt detached.mode()?!, detached.total(), counts.mode()?!, counts.get("a");
wt Counter::<Int>().mode().is_none();
let values := [0,1,1,8,-2];
let table := MexUpdate(values);
wt table.mex(), MexUpdate(0).mex(), MexUpdate(3).mex();
table.set(3,2);wt table.mex();
table.set(1,0);wt table.mex();
table.set(2,100);wt table.mex();
table.set(0,0);wt table.mex();
"#,
        "",
        "a 2 5 3 0\na b Yes\nb 3 a 2 b 3 0\na 4 7 b 3 2\nYes\n2 0 0\n3\n3\n1\n1\n",
    );
}

#[test]
fn mex_and_rectangle_updates_match_direct_simulation() {
    assert_output(
        r#"
fn draw(state: Int, limit: Int) -> Int {
    state = (state * 48271) % 2147483647;
    return state % limit;
}
fn naive_mex(values: Vec<Int>) -> Int {
    let present := [false; values.len() + 1];
    for value in values {
        if 0 <= value && value < present.len() {
            present[value] = true;
        }
    }
    for value in 0 .. present.len() {
        if !present[value] {
            return value;
        }
    }
    return values.len();
}
let state := 314;
for sample in 0 .. 80 {
    let n := draw(state, 10);
    let values := [-1; n];
    let table := if sample % 2 == 0 {
        MexUpdate(n)
    } else {
        for i in 0 .. n {
            values[i] = draw(state, n + 6) - 3;
        }
        MexUpdate(values)
    };
    assert(table.mex() == naive_mex(values));
    if n > 0 {
        for query in 0 .. 25 {
            let index := draw(state, n);
            let value := draw(state, n + 6) - 3;
            table.set(index, value);
            values[index] = value;
            assert(table.mex() == naive_mex(values));
        }
    }
    let height := draw(state, 7);
    let width := draw(state, 7);
    let rectangles := Imos2D(height, width);
    let grid := [[0; width]; height];
    for query in 0 .. 12 {
        let a := draw(state, height + 1);
        let b := draw(state, height + 1);
        let c := draw(state, width + 1);
        let d := draw(state, width + 1);
        let (top, left, bottom, right) := (min(a,b), min(c,d), max(a,b), max(c,d));
        let delta := draw(state, 21) - 10;
        rectangles.add(top, left, bottom, right, delta);
        let expected := 0;
        for row in top .. bottom {
            for column in left .. right {
                grid[row][column] += delta;
                expected += grid[row][column];
            }
        }
        let actual := rectangles.build();
        assert(actual == grid);
        if height > 0 {
            assert(PrefixSum2D(actual).prod(top, left, bottom, right) == expected);
        }
    }
}
wt "OK";
"#,
        "",
        "OK\n",
    );
}

#[test]
fn rerooting_supports_distinct_edge_states_and_cut_directions() {
    assert_output(
        r#"
struct Summary { size:Int; distance_sum:Int128; }
fn combine(a:(Int,Int128), b:(Int,Int128))->(Int,Int128) {
    return (a[0]+b[0],a[1]+b[1]);
}
fn along(value:Summary, weight:Int, id:Int)->(Int,Int128) {
    return (value.size,value.distance_sum+Int128(value.size)*Int128(weight));
}
fn at_vertex(value:(Int,Int128), vertex:Int)->Summary {
    return Summary { size:value[0]+1, distance_sum:value[1] };
}
let tree := Tree(Graph(3,[(1,0,2),(1,2,3)]));
let initial := Summary {size:0,distance_sum:0i128};
let (values,sides) := rerooting_dp_with_edges(tree,(0,0i128),initial,combine,along,at_vertex);
wt values[0].distance_sum, values[1].distance_sum, values[2].distance_sum;
for (from,to,left,right) in sides {
    wt from,to,left.size,left.distance_sum,right.size,right.distance_sum;
}
wt rerooting_dp(tree,(0,0i128),initial,combine,along,at_vertex) == values;
let (only,none) := rerooting_dp_with_edges(Tree(Graph(1)),(0,0i128),initial,combine,along,at_vertex);
wt only[0].size, only[0].distance_sum, none.len();
"#,
        "",
        "7 5 8\n1 0 2 3 1 0\n1 2 2 2 1 0\nYes\n1 0 0\n",
    );
}

#[test]
fn contest_algorithms_reject_invalid_inputs_at_runtime() {
    let case = Case::new(
        r#"
in kind: Int;
if kind == 0 { zero_one_bfs(Graph(4,[(2,3,2)]),0); }
if kind == 1 { tree_diameter(Tree(Graph(2,[(0,1,-1)]))); }
if kind == 2 { PrefixSum2D([[1],[2,3]]); }
if kind == 3 { Imos2D(1,1).add(0,0,2,1,1); }
if kind == 4 { Counter::<Int>().dec(0); }
if kind == 5 { MexUpdate(1).set(-1,0); }
if kind == 6 { Lca(Tree(Graph(1)),0).ancestor(0,-1); }
"#,
    );
    for input in ["0", "1", "2", "3", "4", "5", "6"] {
        let out = if input == "0" {
            case.run(input)
        } else {
            case.execute(input)
        };
        assert!(!out.status.success(), "{input}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("assertion failed"));
    }
}
