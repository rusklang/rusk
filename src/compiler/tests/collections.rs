use super::*;

#[test]
fn rejects_inconsistent_iterator_constraints() {
    let gather = "fn gather<S:IntoIterator<IntoIter=I>,I:Iterator<Item=T>,T>(s:S)->Vec<T>{let c:I=s.into_iter();let t:T=c.next();return [t];}";
    for (source, expected) in [
        (format!("{gather} let x:Vec<Str>=gather([1]);"),"associated type 'Item' does not match"),
        (format!("{gather} wt gather(1);"),"no matching overload of 'gather'"),
        ("fn gather<S:IntoIterator<IntoIter=I>,I,T>(s:S)->Vec<T>{let c:I=s.into_iter();return [];} wt gather([1]);".into(),"no matching overload of 'gather'"),
        ("fn gather<L:IntoIterator<IntoIter=I>,R:IntoIterator<IntoIter=J>,I:Iterator<Item=T>,J:Iterator<Item=T>,T>(l:L,r:R)->Vec<T>{let a:I=l.into_iter();let b:J=r.into_iter();let x:T=a.next();let y:T=b.next();return [x,y];} wt gather([1],[true]);".into(),"associated type 'Item' does not match"),
        ("fn bad<S>(s:S){for x in s{}}".into(),"S: IntoIterator"),
        ("fn bad<S:IntoIterator<IntoIter=I>,I:Iterator<Item=T>,T>(s:S){for x in s{wt x;}}".into(),"T: Writable"),
    ] {
        let error = transpile(&source, Path::new("protocol.rusk")).unwrap_err();
        assert!(error.contains("protocol.rusk:1:") && error.contains(expected), "{source}: {error}");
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
    for (implementation, expected) in [
        (
            "fn __iter__(x:S)->S{return x;} for x in S(){}",
            "for requires IntoIterator",
        ),
        (
            "impl IntoIterator for S {type IntoIter=Int;fn into_iter(self)->Int{return 1;}}",
            "requires 'Iterator'",
        ),
        (
            "impl Iterator for S {type Item=Int;fn next(ref self)->Int{return 1;}}",
            "missing required item 'has_next'",
        ),
        (
            "impl Iterator for S {type Item=Int;fn has_next(ref self)->Bool{return false;}}",
            "missing required item 'next'",
        ),
        (
            "impl Iterator for S {type Item=Int;fn has_next(ref self)->Int{return 0;}fn next(ref self)->Int{return 0;}}",
            "expects Bool, got Int",
        ),
        (
            "impl Iterator for S {type Item=Int;fn has_next(ref self)->Bool{return false;}fn next(ref self){}}",
            "expects Int, got Unit",
        ),
        (
            "impl IntoIteratorMut for S{type IntoIter=RangeIter;fn into_iter_mut(ref self)->RangeIter{return (0..1).into_iter();}} for i in S(){}",
            "must be a variable for a 'ref' parameter",
        ),
    ] {
        let diagnostic = transpile(&format!("struct S{{}} {implementation}"), path).unwrap_err();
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
    let error = transpile("wt [1].contains(false);", path).unwrap_err();
    assert!(error.starts_with("example.rusk:1:8: trait requirement 'Sequence' not satisfied for 'contains' with [Vec<Int>, Bool]"), "{error}");
    assert!(error.contains("associated type 'Item' does not match the required binding (implementation: Int, required: Bool)"), "{error}");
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
        (
            "wt contains(1, 2);",
            "trait requirement 'Sequence' not satisfied for 'contains' with [Int, Int]",
        ),
        (
            r#"wt "abc".contains(0);"#,
            "string search expects Char or Str",
        ),
        ("wt contains([]);", "'contains' expects two arguments"),
        ("wt [true] == [1];", "requires operands of the same type"),
        (
            "let a = 1; a[0] = 2;",
            "indexed assignment requires IndexSet for Int",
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
        fn first<S:IntoIterator<IntoIter=I>,I:Iterator<Item=T>,T>(s:S)->T {
            let c:I=s.into_iter();
            let t:T=c.next();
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
fn tuple_keys_require_explicit_parentheses() {
    for statement in ["wt d[1, 2];", "d[1, 2] = 7;", "d[1, 2] += 3;", "wt d[1,];"] {
        let source = format!("let d = Dict::<(Int, Int), Int>(); {statement}");
        let diagnostic = transpile(&source, Path::new("tuple_key.rusk")).unwrap_err();
        assert!(diagnostic.contains("syntax error"), "{diagnostic}");
    }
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
        (
            "fn f<T:Index<Int,Vec<Int>>>(ref x:T){x[0][0]=1;}",
            "T: IndexSet<Int, _>",
        ),
        (
            "fn f<T:IndexSet<Int,Vec<Int>>>(ref x:T){x[0][0]=1;}",
            "T: Index<Int, _>",
        ),
        (
            "let x=PersistentArray([[1]]); x[0][0]+=1;",
            "indexed assignment requires IndexSet",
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

#[test]
fn reduce_checks_the_callback_even_for_an_empty_source() {
    for (source, message) in [
        (
            "let xs:Vec<Int>=[]; wt xs.reduce((x,y)=>true).is_none();",
            "cannot assign Bool to 'accumulator' of type Int",
        ),
        (
            "wt [1].reduce(x=>x).is_none();",
            "expected 2 lambda parameter(s), got 1",
        ),
        ("wt [1].collect(1);", "no matching overload of 'collect'"),
    ] {
        let error = transpile(source, Path::new("reduce.rusk")).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn slice_subscripts_require_integer_bounds_and_cannot_be_assigned() {
    let path = Path::new("slice.rusk");
    for source in [
        "let a = [1, 2]; a[0..1] = [3];",
        "let a = [1, 2]; a[..][0] = 3;",
        "let s = \"abc\"; s[1..] = \"d\";",
        "wt [1, 2][true..];",
        "wt [1, 2][..false];",
        "let end = 1i128; wt [1, 2][0..end];",
        "let r = 1..;",
        "let r = ..2;",
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(error.starts_with("slice.rusk:1:"), "{source}: {error}");
    }
}

#[test]
fn checks_array_literal_shape_and_element_type() {
    for (source, expected) in [
        ("let a:[Int;2]=[1];", "expected 2 array elements, got 1"),
        ("let a:[Int;2]=[1;3];", "expected 2 array elements, got 3"),
        (
            "let a:Array<Int>=[true];",
            "expected Vec<Int>, got Vec<Bool>",
        ),
        (
            "fn pair(a:[Int;2]){} pair([1]);",
            "expected 2 array elements, got 1",
        ),
        (
            "let a:[[Int;1];1]=[[1,2]];",
            "expected 1 array elements, got 2",
        ),
    ] {
        let error = transpile(source, Path::new("array.rusk")).unwrap_err();
        assert!(
            error.contains("array.rusk:1:") && error.contains(expected),
            "{source}: {error}"
        );
    }
}

#[test]
fn array_literals_use_the_library_constructor() {
    let source = "fn Array<T>(v:Vec<T>)->Array<T>{return Array(1,v[0]);} let a:Array<Int>=[1,2]; wt a.len();";
    transpile(source, Path::new("array.rusk")).unwrap();
}

#[test]
fn persistent_array_only_exposes_immutable_versions() {
    for (operation, expected) in [
        ("a[0] = 2;", "indexed assignment requires"),
        ("a.length = 8;", "fields of 'PersistentArray' are private"),
        ("wt a.children;", "fields of 'PersistentArray' are private"),
        ("wt pa_leaf(1);", "undefined function 'pa_leaf'"),
    ] {
        let source = format!("let a = PersistentArray([1]); {operation}");
        let error = transpile(&source, Path::new("versions.rusk")).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn checks_sequence_requirements_before_use() {
    for (source, expected) in [
        ("fn f<A>(a:A){a.get(0);}", "A: Sequence"),
        (
            "fn f<A:Sequence>(a:A){a.get(true);}",
            "expects Int, got Bool",
        ),
        (
            "fn f<A:Sequence>(ref a:A,x:A::Item){a.set(0,x);}",
            "SequenceMut",
        ),
        (
            "fn f<A:SequenceMut<Int>>(ref a:A){} let a=PersistentArray([1]); f(a);",
            "trait requirement 'SequenceMut'",
        ),
        (
            "fn f<A:PersistentSequence<Int>>(a:A){} f([1]);",
            "trait requirement 'PersistentSequence'",
        ),
    ] {
        let error = transpile(source, Path::new("sequence.rusk")).unwrap_err();
        assert!(
            error.contains("sequence.rusk:1:") && error.contains(expected),
            "{source}: {error}"
        );
    }
}

#[test]
fn rejects_incompatible_monoid_requirements() {
    for (source, expected) in [
        (
            "fn f<M: Monoid<Value=Bool>>(m:M){} f(SumMonoid(0));",
            "associated type 'Value' does not match",
        ),
        (
            "fn f<M: ActedMonoid<Int>>(m:M){} f(SumMonoid(0));",
            "trait requirement 'ActedMonoid'",
        ),
        ("let a = SumMonoid(true);", "trait requirement 'Add'"),
    ] {
        let error = transpile(source, Path::new("monoid.rusk")).unwrap_err();
        assert!(
            error.contains("monoid.rusk:1:") && error.contains(expected),
            "{source}: {error}"
        );
    }
}

#[test]
fn immutable_foldable_storage_is_private() {
    for (operation, expected) in [
        (
            "wt t.root;",
            "fields of 'PersistentFoldableArray' are private",
        ),
        ("t[0] = 1;", "indexed assignment requires IndexSet"),
        ("wt pf_leaf(1);", "undefined function 'pf_leaf'"),
    ] {
        let source = format!("let t=PersistentFoldableArray([1],SumMonoid(0)); {operation}");
        let error = transpile(&source, Path::new("tree.rusk")).unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn dynamic_sequence_capabilities_and_storage_are_checked() {
    for (source, expected) in [
        (
            "let a=DynamicSequence([1]); wt a.version.len();",
            "fields of 'DynamicSequence' are private",
        ),
        (
            "let a=PersistentDynamicSequence([1]); a[0]=2;",
            "indexed assignment requires IndexSet",
        ),
        (
            "let a=DynamicSequence([1]); wt a.prod(0,1);",
            "no matching overload of 'prod'",
        ),
        ("wt avl_index(1,0);", "undefined function 'avl_index'"),
    ] {
        let error = transpile(source, Path::new("editable.rusk")).unwrap_err();
        assert!(
            error.contains("editable.rusk:1:") && error.contains(expected),
            "{source}: {error}"
        );
    }
}

#[test]
fn membership_never_falls_back_to_structural_equality() {
    let path = Path::new("membership.rusk");
    for call in [
        "contains::<X>(a, x)",
        "a.contains::<X>(x)",
        "contains::<Vec<X>, X, Int>(a, x)",
    ] {
        for implementation in [
            "",
            "impl PartialEq for X { fn eq(self, other: Self) -> Bool { return true; } }",
        ] {
            let code = format!(
                "struct X {{ n:Int; }} {implementation} let x=X {{ n:1 }}; let a=[x]; wt {call};"
            );
            let error = transpile(&code, path).unwrap_err();
            assert!(
                error.contains("no matching specialization of 'contains'"),
                "{error}"
            );
        }
    }
    for call in [
        "a.contains(x)",
        "contains(a,x)",
        "contains::<Vec<X>, X>(a,x)",
    ] {
        let code = format!("struct X {{ n:Int; }} let x=X {{ n:1 }}; let a=[x]; wt {call};");
        let error = transpile(&code, path).unwrap_err();
        assert!(error.contains("PartialEq"), "{error}");
    }
    let error = transpile(
        "fn f<T:PartialEq>(a:Vec<T>,x:T)->Bool{return contains::<T>(a,x);}",
        path,
    )
    .unwrap_err();
    assert!(
        error.contains("no matching specialization of 'contains'"),
        "{error}"
    );
}

#[test]
fn fixed_array_literal_lengths_are_checked_after_constant_substitution() {
    let path = Path::new("length.rusk");
    for (ty, literal) in [("N", "[x,x]"), ("2", "[x;N]"), ("N", "[x;N]")] {
        let src = format!("fn make<T,N:Int>(x:T)->StaticArray<T,{ty}>{{return {literal};}}");
        for call in ["", "wt make::<Int,2>(3)[0];", "wt make::<Bool,2>(true)[0];"] {
            transpile(&format!("{src}{call}"), path).unwrap_or_else(|e| panic!("{src}{call}: {e}"));
        }
        let result = transpile(&format!("{src}\nwt make::<Int,3>(1)[0];"), path);
        if ty == "N" && literal == "[x;N]" {
            result.unwrap();
        } else {
            let msg = result.unwrap_err();
            assert!(
                msg.starts_with("length.rusk:1:")
                    && msg.contains("array elements, got")
                    && msg.contains("length.rusk:2:"),
                "{msg}"
            );
        }
    }
}
