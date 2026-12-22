use super::*;

#[test]
fn rejects_inconsistent_iterator_constraints() {
    let collect =
        "fn collect<S,I,T>(s:S)->Vec<T>{let c:I=__iter__(s);let t:T=__iter_next__(c);return [t];}";
    let mismatch = format!("{collect} let x:Vec<Str>=collect([1]);");
    let error = transpile(&mismatch, Path::new("protocol.rusk")).unwrap_err();
    assert!(
        error.contains("protocol.rusk:1:") && error.contains("expected Vec<Str>, got Vec<Int>"),
        "{error}"
    );
    for source in [
            format!("{collect} wt collect(1);"),
            "fn collect<S,I,T>(s:S)->Vec<T>{let c:I=__iter__(s);return [];} wt collect([1]);".into(),
            "fn collect<L,R,I,J,T>(l:L,r:R)->Vec<T>{let a:I=__iter__(l);let b:J=__iter__(r);let x:T=__iter_next__(a);let y:T=__iter_next__(b);return [x,y];} wt collect([1],[true]);".into(),
        ] {
            let error = transpile(&source, Path::new("protocol.rusk")).unwrap_err();
            assert!(error.contains("protocol.rusk:1:") && error.contains("no matching overload of 'collect'"), "{source}: {error}");
        }
}
#[test]
fn reports_the_element_comparison_result_type() {
    let source = "struct Key{value:Int;} impl PartialEq for Key {fn eq(self,b:Self)->Int{return 1;}} wt [Key{value:1}]==[Key{value:1}];";
    let error = transpile(source, Path::new("comparison.rusk")).unwrap_err();
    assert!(
        error.contains("comparison.rusk:1:")
            && error.contains("trait 'PartialEq' expects Bool, got Int"),
        "{error}"
    );
}
#[test]
fn free_equality_hook_does_not_satisfy_trait_bounds() {
    let source = "struct Key{value:Int;} fn __eq__(a:Key,b:Key)->Bool{return true;} wt [Key{value:1}]==[Key{value:1}];";
    let e = transpile(source, Path::new("comparison.rusk")).unwrap_err();
    assert!(
        e.contains("trait requirement 'PartialEq'") && e.contains("Key"),
        "{e}"
    );
}

#[test]
fn diagnoses_incomplete_iterator_protocols() {
    let path = Path::new("cursor.rusk");
    let start = "fn __iter__(x: Int) -> Int { return x; }";
    for (hooks, expected) in [
        ("fn __iter__(x: Int) {}", "'__iter__' must return a value"),
        (
            "fn __iter__(ref x: Int) -> Int { return x; }",
            "must be a variable for a 'ref' parameter",
        ),
        (start, "for requires a matching '__iter_has_next__' for Int"),
        (
            &format!("{start} fn __iter_has_next__(x: Int) -> Int {{ return x; }}"),
            "'__iter_has_next__' must return Bool",
        ),
        (
            &format!("{start} fn __iter_has_next__(x: Int) -> Bool {{ return false; }}"),
            "for requires a matching '__iter_next__' for Int",
        ),
        (
            &format!(
                "{start} fn __iter_has_next__(x: Int) -> Bool {{ return false; }} fn __iter_next__(x: Int) {{}}"
            ),
            "'__iter_next__' must return a value",
        ),
    ] {
        let diagnostic = transpile(&format!("{hooks} for i in 3 {{}}"), path).unwrap_err();
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
}
#[test]
fn rejects_mutation_even_in_short_circuit_callbacks() {
    for call in [
        "sort_by_comp(a,(l:Int,r:Int)=>{a.push_back(1);l<r});",
        "sort_by_key(a,(x:Int)=>{a.push_back(1);x});",
        "all(a,(x:Int)=>{a.push_back(3);false});",
        "any(a,(x:Int)=>{a.push_back(3);true});",
        "fold(a,0,(s:Int,x:Int)=>{a.push_back(3);s+x});",
        "scan(a,0,(s:Int,x:Int)=>{a.push_back(3);s+x});",
    ] {
        let source = format!("let a=[2,1];{call}");
        let error = transpile(&source, Path::new("callback.rusk")).unwrap_err();
        assert!(
            error.contains("callback.rusk:1:")
                && error.contains("captured variable 'a' is read-only"),
            "{call}: {error}"
        );
    }
}
#[test]
fn reports_invalid_aggregations_and_captured_sequence_writes() {
    for (source, message) in [
        ("min([1.0,2.0]);", "trait requirement 'Ord'"),
        (
            "struct Entry{x:Int;} let a:Vec<Entry> = []; sum(a);",
            "trait requirement 'Default'",
        ),
        (
            "let a=[1,2];min_by_comp(a,(x:Int,y:Int)=>{a.push_back(0);x<y});",
            "captured variable 'a' is read-only",
        ),
        (
            "let a=[[1]];let change=()=>{a[0].pop()};",
            "captured variable 'a' is read-only",
        ),
        (
            "let a=[1];let change=()=>{a[0]=2;};",
            "captured variable 'a' is read-only",
        ),
        (
            "fn check(){struct Item{number:Int;}let a=[Item{number:1}];fn compare(x:Item,y:Item)->Bool{a.push_back(x);return true;}min_by_comp(a,compare);}check();",
            "captured variable 'a' is read-only",
        ),
        (
            "fn check(){struct Item{number:Int;}let a=[Item{number:1}];fn __add__(x:Item,y:Item)->Item{a.push_back(x);return y;}__add__(a[0],Item{number:0});}check();",
            "captured variable 'a' is read-only",
        ),
    ] {
        let error = transpile(source, Path::new("aggregate.rusk")).unwrap_err();
        assert!(
            error.contains("aggregate.rusk:1:") && error.contains(message),
            "{source}: {error}"
        );
    }
}
#[test]
fn default_requires_an_explicit_implementation() {
    let path = Path::new("default.rusk");
    let message = transpile("fn bad<T>()->T{return T::default();}", path).unwrap_err();
    assert!(message.contains("require T: Default"), "{message}");
    for dictionary in ["Dict", "OrderedDict"] {
        let source = format!(
            "struct V{{x:Int;}} fn V()->V{{return V{{x:1}};}} let d={dictionary}::<Int,V>();let v=d[1];"
        );
        let message = transpile(&source, path).unwrap_err();
        assert!(message.contains("trait requirement 'Default'"), "{message}");
    }
}
#[test]
fn empty_hash_containers_validate_custom_key_equality() {
    let path = Path::new("key.rusk");
    let declaration = "struct Key{x:Int;} impl PartialEq for Key {fn eq(self,b:Self)->Bool{return true;}} impl Eq for Key {}";
    for constructor in ["Set::<Key>()", "Dict::<Key, Int>()", "Set::<(Key, Int)>()"] {
        let source = format!("{declaration} let values={constructor};");
        let message = transpile(&source, path).unwrap_err();
        assert!(message.contains("key.rusk:1:"), "{message}");
        assert!(message.contains("'Hash'"), "{message}");
    }
}
#[test]
fn hash_contracts_are_checked_before_instantiation() {
    for (source, expected) in [
        ("fn key<T>(x:T)->Int{return hash(x);}", "'T: Hash'"),
        (
            "#[derive(Hash)] struct Key<T>{x:T;} impl<T> PartialEq for Key<T>{fn eq(self,b:Self)->Bool{return true;}}",
            "requires a handwritten Hash",
        ),
        (
            "struct Key{} fn __hash__(x:Key)->Int{return 1;} wt hash(Key());",
            "'Hash'",
        ),
    ] {
        let message = transpile(source, Path::new("hash.rusk")).unwrap_err();
        assert!(
            message.contains("hash.rusk:1:") && message.contains(expected),
            "{message}"
        );
    }
}
#[test]
fn keeps_compression_keys_private_and_checks_index_signatures() {
    let path = Path::new("lookup.rusk");
    for (source, message) in [
        (
            "let c=Compress([9]); wt c.keys[0];",
            "fields of 'Compress' are private",
        ),
        (
            "let c=Compress([9]); c.keys.push(0);",
            "fields of 'Compress' are private",
        ),
        (
            "type C=Compress<Int>; let c=C {keys:[3,2]};",
            "cannot initialize opaque type",
        ),
        (
            "let c=Compress([9]); c[0]=1;",
            "indexed assignment requires",
        ),
        (
            "struct A{} fn __getitem__(a:A,i:Int){} let a=A(); wt a[1];",
            "indexing requires Index or IndexMut",
        ),
        (
            "struct A{} impl IndexMut<Int,Bool> for A{fn index(ref self,i:Int)->Bool{return true;}} wt A()[1];",
            "must be a variable",
        ),
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
    transpile(
        "struct Compress<T>{keys:T;} let x=Compress::<Int>{keys:5}; wt x.keys;",
        path,
    )
    .unwrap();
}
#[test]
fn checks_readonly_slice_indices() {
    for (source, message) in [
        ("let s = readonly_slice([1]); s[0] = 5;", "IndexSet"),
        (
            "let s = readonly_slice([[1]]); s[0][0] = 5;",
            "indexed assignment requires",
        ),
        (
            "let s = readonly_slice([1]); s.view.owner[0] = 5;",
            "fields of 'ReadonlySlice' are private",
        ),
        (
            "let s = slice(readonly_slice([1]), 0, 1); s[0] = 5;",
            "IndexSet",
        ),
    ] {
        let error = transpile(source, Path::new("example.rusk")).unwrap_err();
        assert!(error.contains(message), "{source}: {error}");
    }
}
#[test]
fn diagnoses_invalid_array_operations() {
    let path = Path::new("example.rusk");
    for (source, diagnostic) in [
        ("in a: Vec<Int>;", "array input requires a length"),
        ("in a(1): Int;", "scalar input cannot specify a length"),
        ("in a(false): Vec<Int>;", "expected Int"),
        (
            "let a: Vec<Int> = [[]];",
            "expected Vec<Int>, got Vec<Vec<Int>>",
        ),
        ("in a(1): Vec<Vec<Int>>;", "array input requires 2 lengths"),
        (
            "in a(1,1,1): Vec<Vec<Int>>;",
            "array input requires 2 lengths",
        ),
        ("let a = [1, false];", "expected Int"),
        ("let a = [true, 0];", "expected Bool"),
        (
            "let a: Vec<Bool> = [0];",
            "expected Vec<Bool>, got Vec<Int>",
        ),
        ("let a = [false]; a[0] = 1;", "expected Bool"),
        ("wt contains(1, 2);", "'contains' expects a vector or Str"),
        ("wt [1].contains(false);", "expected Int, got Bool"),
        (
            r#"wt "abc".contains(0);"#,
            "string search expects Char or Str",
        ),
        ("wt contains([]);", "'contains' expects two arguments"),
        ("wt [true] == [1];", "requires operands of the same type"),
        (
            "let a = 1; a[0] = 2;",
            "indexed assignment requires a vector or Str",
        ),
        ("wt [1]['a'];", "expected Int"),
        (r#"let s = "x"; s[0] = 1;"#, "expected Char"),
        (
            r#"let s = "x"; s[0] -= 'x';"#,
            "trait requirement 'SubAssign<Char>' not satisfied for Char at '-='",
        ),
        ("wt Char([]);", "cannot convert Vec<Int> to Char"),
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(
            error.lines().next().unwrap().ends_with(diagnostic),
            "{error}"
        );
    }
}
#[test]
fn checks_vector_push_and_pop() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("let a = []; wt a.push(1);", "no output writer for Unit"),
        ("let a = []; a.push(false);", "expected Int"),
        ("let a = []; a.push();", "'push' expects two arguments"),
        ("let a = []; wt a.pop(1);", "'pop' expects one argument"),
        ("wt pop([1]);", "expected a vector variable"),
        (
            "struct R { v:Vec<Int>; } fn f(ref v:Vec<Int>) {} let r=R{v:[]}; f(r.v);",
            "must be a variable",
        ),
        ("let a = 1; a.push(2);", "expected a vector or Str variable"),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{diagnostic}");
    }
}

#[test]
fn iterator_constraints_reuse_parameter_indices_across_distinct_calls() {
    let source = r#"
        fn first<S,I,T>(s:S)->T {
            let c:I=__iter__(s);
            let t:T=__iter_next__(c);
            return t;
        }
        let n:Int=first([1]);
        let c:Char=first("abc");
        let b:Bool=first([true]);
        let m:Int=first(3..10);
        wt n, c, b, m;
    "#;
    transpile(source, Path::new("cursor.rusk")).unwrap();
}

#[test]
fn checks_generic_index_reads_and_writes_independently() {
    for (source, reason) in [
        (
            "fn f<T:IndexSet<Int,Bool>>(ref x:T){x[0]=1;}",
            "expects Bool, got Int",
        ),
        (
            "fn f<T:Index<Int,Int>>(x:T)->Bool{return x[0];}",
            "expects Bool, got Int",
        ),
        ("fn f<T>(x:Vec<Int>,i:T){wt x[i];}", "expects Int, got T"),
        (
            "fn f<T>(x:T){wt x[0];}",
            "T: Index<Int, _> or T: IndexMut<Int, _>",
        ),
        (
            "fn f<T:Index<Int,Int>>(ref x:T){x[0]=1;}",
            "T: IndexSet<Int, _>",
        ),
        (
            "fn f<T:IndexSet<Int,Int>>(ref x:T){x[0]+=1;}",
            "T: Index<Int, _>",
        ),
        ("fn f<T:Index<Bool,Int>>(x:T){wt x[0];}", "T: Index<Int, _>"),
        (
            "fn f<T:Index<Int,Int>+IndexSet<Int,Bool>>(ref x:T){x[0]+=1;}",
            "matching read and write types",
        ),
        (
            "fn f<V>(ref d:Dict<Int,V>){wt d[0];}",
            "cannot prove IndexMut",
        ),
        (
            "struct X{} impl Index<Int,Int> for X{fn index(self,k:Int){}}",
            "expects Int, got Unit",
        ),
    ] {
        let diagnostic = transpile(source, Path::new("index.rusk")).unwrap_err();
        assert!(diagnostic.contains(reason), "{source}: {diagnostic}");
    }
}
