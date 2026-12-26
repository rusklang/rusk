use super::*;

#[test]
fn trait_index_checks_forward_references_diamonds_and_defaults() {
    let source = "
        trait Top: Left + Right {}
        trait Left: Base {}
        trait Right: Base {}
        trait Base {
            type Item;
            const N: Int = 2;
            fn get(self) -> Self::Item;
            fn width(self) -> Int { return 1; }
        }
        impl Base for Int {
            type Item = Int;
            fn get(self) -> Int { return self; }
        }
        impl Left for Int {}
        impl Right for Int {}
        impl Top for Int {}
        wt 42;
    ";
    transpile(source, Path::new("traits.rusk")).unwrap();
}

#[test]
fn invalid_contract_declarations_are_rejected_without_calls() {
    for (source, reason) in [
        ("trait A {} trait A {}", "duplicate trait 'A'"),
        ("trait A: B {} trait B: A {}", "A -> B -> A"),
        ("trait A: A {}", "A -> A"),
        ("trait A: Missing {}", "unknown trait 'Missing'"),
        ("trait A<T> {} trait B: A {}", "expects 1 arguments"),
        (
            "trait A { type X; const X: Int; }",
            "duplicate associated item",
        ),
        (
            "trait A { type X; } impl A for Int {}",
            "missing required item 'X'",
        ),
        (
            "trait A {} impl A for Int { type X = Int; }",
            "not a member",
        ),
        (
            "trait A { fn f(ref self); } impl A for Int { fn f(self) {} }",
            "incompatible declaration",
        ),
        ("impl Int { fn f(self); }", "requires a definition"),
        ("fn f<T: Missing>() {}", "unknown trait 'Missing'"),
        ("fn f<T>() where T: Missing {}", "unknown trait 'Missing'"),
        (
            "trait A { type X; } fn f<T:A<X=Int,X=Bool>>() {}",
            "duplicate associated binding",
        ),
    ] {
        let message = transpile(source, Path::new("traits.rusk")).unwrap_err();
        assert!(
            message.starts_with("traits.rusk:") && message.contains(reason),
            "{source}: {message}"
        );
    }
}

#[test]
fn trait_implementation_overlap_unifies_all_arguments() {
    let path = Path::new("overlap.rusk");
    for code in [
        "trait A {} impl A for Int {} impl A for Int {}",
        "trait A {} type I=Int; impl A for I {} impl A for Int {}",
        "trait A {} impl<T> A for Vec<T> {} impl A for Vec<Int> {}",
        "trait A<T> {} impl<U> A<U> for U {} impl A<Int> for Int {}",
        "trait A<N:Int> {} impl<N:Int> A<N> for Int {} impl A<5> for Int {}",
        "trait A {} trait B {} impl<T:A> B for T {} impl B for Int {}",
    ] {
        let e = transpile(code, path).unwrap_err();
        assert!(
            e.contains("overlapping implementations")
                && e.contains("conflicting implementation here"),
            "{e}"
        );
    }
    for code in [
        "trait A<T> {} impl<U> A<U> for U {} impl A<Bool> for Int {}",
        "trait A<N:Int> {} impl A<1> for Int {} impl A<2> for Int {}",
        "trait A<T> {} impl<T> A<Vec<T>> for T {} impl<T> A<T> for Vec<T> {}",
        "trait A {} impl<T> A for Vec<T> {} impl<T> A for Option<T> {}",
    ] {
        transpile(code, path).unwrap();
    }
}

#[test]
fn trait_bounds_select_viable_candidates_and_explain_failures() {
    let path = Path::new("bounds.rusk");
    let declarations = "
        trait A {}
        impl A for Int {}
        impl<T:A> A for Vec<T> {}
        fn accept<T>(x:T) where T:A {}
    ";
    transpile(&format!("{declarations} accept(1); accept([[1]]);"), path).unwrap();
    let error = transpile(&format!("{declarations} accept([[false]]);"), path).unwrap_err();
    for reason in [
        "trait requirement 'A'",
        "implementation requires 'A'",
        "no matching implementation",
    ] {
        assert!(error.contains(reason), "{error}");
    }
    transpile(
        &format!(
            "{declarations}
        trait B {{}}
        impl B for Bool {{}}
        fn pick<T:A>(x:T)->Int{{return 1;}}
        fn pick<T:B>(x:T)->Bool{{return true;}}
        let n:Int=pick(1);let b:Bool=pick(false);
    "
        ),
        path,
    )
    .unwrap();
}

#[test]
fn recursive_trait_requirements_terminate() {
    let err = transpile(
        "trait A{} impl<T:A> A for T {} fn f<T:A>(x:T) {} f(1);",
        Path::new("cyclic.rusk"),
    )
    .unwrap_err();
    assert!(
        err.contains("cyclic or excessively deep trait requirement"),
        "{err}"
    );
}

#[test]
fn associated_signatures_are_checked_before_use() {
    let path = Path::new("associated.rusk");
    for (program, reason) in [
        (
            "trait A {type X;fn f(self)->Vec<Self::X>;} impl A for Int{type X=Int;fn f(self)->Vec<Bool>{return [true];}}",
            "expects Vec<Int>, got Vec<Bool>",
        ),
        (
            "trait A<T>{fn f(self,x:T);} impl A<Int> for Int{fn f(self,x:Bool){}}",
            "expects Int, got Bool",
        ),
        (
            "trait A {type X; type Y;} impl A for Int{type X=Self::Y;type Y=Self::X;}",
            "cyclic associated type",
        ),
        (
            "trait A {const N:Int;} impl A for Int{const N:Bool=true;}",
            "expects Int, got Bool",
        ),
    ] {
        let e = transpile(program, path).unwrap_err();
        assert!(e.contains(reason), "{e}");
    }
    transpile("trait A {type X;type Y;fn f(self)->Self::X;} impl A for Int{type X=Self::Y;type Y=Int;fn f(self)->Int{return self;}} wt 1.f();",path).unwrap();
}

#[test]
fn impl_obligations_and_associated_bindings() {
    let path = Path::new("requires.rusk");
    for (code, reason) in [
        (
            "trait A {} trait B:A {} impl B for Int {}",
            "implementation of 'B' requires 'A'",
        ),
        (
            "trait A {} trait B {type X:A;} impl B for Int {type X=Bool;}",
            "requires 'A'",
        ),
        (
            "trait A { type X; } impl A for Int {type X=Bool;} fn f<T:A<X=Int>>(x:T){} f(1);",
            "associated type 'X' does not match",
        ),
        (
            "trait A {} fn f<T:A<X=Int>>(x:T){}",
            "unknown associated type 'X'",
        ),
    ] {
        let e = transpile(code, path).unwrap_err();
        assert!(e.contains(reason), "{e}");
    }
    transpile("trait A {} trait B:A {type X:A;} impl<T:A> B for Vec<T>{type X=T;} impl<T:A> A for Vec<T>{} impl A for Int {} fn use_it<T:B<X=Int>>(x:T){} use_it([1]);",path).unwrap();
}

#[test]
fn default_method_constraints_belong_to_the_specific_impl() {
    let path = Path::new("defaults.rusk");
    let defs = "
        trait Numeric {}
        impl Numeric for Int {}
        trait Logical {}
        impl Logical for Bool {}
        trait Ready { fn ready(self)->Bool {return true;} }
        impl<T:Numeric> Ready for Vec<T> {}
        impl<U:Logical> Ready for Option<U> {}
    ";
    transpile(
        &format!("{defs} let xs=[1]; let b=Some(true); wt xs.ready(), b.ready();"),
        path,
    )
    .unwrap();
    for (expr, bound) in [("[true]", "Numeric"), ("Some(1)", "Logical")] {
        let err = transpile(&format!("{defs} let x={expr}; wt x.ready();"), path).unwrap_err();
        assert!(err.contains(bound), "{err}");
    }
}

#[test]
fn projected_types_use_receiver_bindings_and_never_infer_them_backwards() {
    let path = Path::new("projection.rusk");
    let defs = "
        trait Values { type Item; }
        impl<T> Values for Vec<T> { type Item=T; }
        fn pair<V:Values>(v:V, a:V::Item)->Vec<V::Item> {let x:V::Item=a;return [x,x];}
        fn ambiguous<V:Values>(a:V::Item) {}
    ";
    transpile(
        &format!("{defs} let x:Vec<Int>=pair([1],2);let y:Vec<Bool>=pair([true],false);"),
        path,
    )
    .unwrap();
    for code in ["pair([1],true);", "ambiguous(1);"] {
        let e = transpile(&format!("{defs}{code}"), path).unwrap_err();
        assert!(e.contains("no matching overload"), "{e}");
    }
    for (code, reason) in [
        (
            "trait A{type X;} trait B{type X;} fn f<T:A+B>(x:T)->T::X{}",
            "ambiguous associated type",
        ),
        ("fn f<T>(x:T)->T::X{}", "no bound declares associated type"),
    ] {
        let e = transpile(code, path).unwrap_err();
        assert!(e.contains(reason), "{e}");
    }
}

#[test]
fn where_predicates_check_associated_types_independently_of_order() {
    let path = Path::new("where.rusk");
    let defs = "
        trait Provides {type Item;}
        trait Marker {}
        trait Valid {}
        impl Marker for Int {}
        impl<T> Valid for T where T::Item:Marker, T:Provides {}
        impl<T> Provides for Vec<T> {type Item=T;}
        fn verify<T>(x:T) where T::Item:Marker,T:Provides {}
        fn valid<T:Valid>(x:T) {}
    ";
    transpile(&format!("{defs} verify([1]);valid([1]);"), path).unwrap();
    for call in ["verify([true]);", "valid([true]);"] {
        let err = transpile(&format!("{defs} {call}"), path).unwrap_err();
        assert!(err.contains("Marker"), "{err}");
    }
}

#[test]
fn static_calls_bind_owner_arguments_and_preserve_enum_constructors() {
    let path = Path::new("static.rusk");
    transpile(
        "
        impl<T> Vec<T> {
            fn replace(ref xs: Self, *, x: T) { xs[0] = x; }
            fn first(xs: Self) -> T { return xs[0]; }
        }
        enum Entry<T> { first(T) }
        let xs = [1];
        Vec::<Int>::replace(xs,x:5);
        let x: Int = Vec::<Int>::first(xs);
        let e: Entry<Int> = Entry::first(x);
    ",
        path,
    )
    .unwrap();
    let e = transpile("impl Int {fn inc(ref x:Int){x+=1;}} Int::inc(1);", path).unwrap_err();
    assert!(e.contains("ref"), "{e}");
}

#[test]
fn associated_constants_check_value_kind_and_project_into_lengths() {
    let path = Path::new("constant.rusk");
    let defs = "
        trait Length {const N:Int;}
        struct Size<N:Int> {x:Int;}
        impl<N:Int> Length for Size<N> {const N:Int=N;}
        fn same<T:Length>(x:T,y:Size<T::N>) -> Int {return T::N;}
        let a=Size::<3>{x:0};
    ";
    transpile(&format!("{defs} wt same(a,a),Size::<4>::N;"), path).unwrap();
    for (code, reason) in [
        (
            format!("{defs} wt same(a,Size::<2>{{x:0}});"),
            "no matching overload",
        ),
        (
            "trait A {const N:Int;} impl A for Int {const N:Int=false;}".into(),
            "expected a constant Int",
        ),
        (
            "impl Int {const B:Bool=7;}".into(),
            "expected a constant Bool",
        ),
        (
            "trait A {const B:Bool;} fn f<T:A>()->T::B {}".into(),
            "expected a type",
        ),
    ] {
        let e = transpile(&code, path).unwrap_err();
        assert!(e.contains(reason), "{e}");
    }
}

#[test]
fn abstract_receivers_are_checked_before_instantiation() {
    let path = Path::new("abstract.rusk");
    let defs = "trait A { fn fetch(self) -> Int; fn make() -> Int; }
                trait B { fn fetch(self) -> Int; }";
    for (body, reason) in [
        (
            "fn bad<T>(x:T) { let alias=x; wt alias.fetch(); }",
            "missing trait bound",
        ),
        ("fn bad<T>() { wt T::make(); }", "require T: A"),
        (
            "fn bad<T:A+B>(x:T) { if true { wt x.fetch(); } }",
            "ambiguous method 'fetch'",
        ),
    ] {
        let e = transpile(&format!("{defs} {body}"), path).unwrap_err();
        assert!(e.contains(reason), "{e}");
    }
    transpile(
        &format!(
            "{defs}
        trait Left: A {{}} trait Right: A {{}}
        fn good<T>(x:T) where T: Left + Right {{ wt x.fetch(); }}
    "
        ),
        path,
    )
    .unwrap();
}

#[test]
fn parent_projections_substitute_arguments_and_merge_diamonds() {
    let code = "
        trait Base<T> { type Item; fn item(self) -> Self::Item; }
        trait Left<X>: Base<Vec<X>> {}
        trait Right<X>: Base<Vec<X>> {}
        trait Both: Left<Int> + Right<Int> {}
        impl Base<Vec<Int>> for Int {
            type Item = Int;
            fn item(self) -> Int { return self; }
        }
        impl Left<Int> for Int {}
        impl Right<Int> for Int {}
        impl Both for Int {}
        fn get<T: Both>(x: T) -> T::Item { return x.item(); }
        wt get(7);
    ";
    transpile(code, Path::new("inherited.rusk")).unwrap();
}

#[test]
fn inherited_projections_distinguish_different_trait_arguments() {
    let code = "
        trait Base<T> { type Item; }
        trait Left: Base<Int> {}
        trait Right: Base<Bool> {}
        fn get<T: Left + Right>(x: T::Item) {}
    ";
    let e = transpile(code, Path::new("inherited.rusk")).unwrap_err();
    assert!(e.contains("ambiguous associated"), "{e}");
}

#[test]
fn unused_generic_callers_must_prove_forwarded_requirements() {
    let defs = "
        trait Marker {}
        trait ChildMarker: Marker {}
        trait Source { type Item; }
        impl<T: Marker> Marker for Vec<T> {}
        fn needs<U: Marker>(x: U) {}
        fn require_type<U: Marker>() {}
        fn passthrough<U>(x: U) -> U { return x; }
        fn need_element<U: Marker>(x: Vec<U>) {}
    ";
    let path = Path::new("forward.rusk");
    for (params, body) in [
        ("<T>(x:T)", "needs(x);"),
        ("<T>(x:T)", "let y=passthrough(x); y.needs();"),
        ("<T>(x:T)", "needs([x]);"),
        ("<T>(x:T)", "require_type::<T>();"),
        ("<T>(xs:Vec<T>)", "needs(xs[0]);"),
        ("<T>(xs:Vec<T>)", "need_element(xs);"),
        ("<T:Source>(x:T::Item)", "needs(x);"),
    ] {
        let source = format!("{defs} fn unused{params} {{ {body} }}");
        let e = transpile(&source, path).unwrap_err();
        assert!(
            e.contains("cannot prove trait requirement")
                && e.contains("Marker")
                && e.contains("required here")
                && e.contains("unused"),
            "{body}: {e}"
        );
    }
    transpile(
        &format!(
            "{defs}
        fn good<T: ChildMarker>(x:T) {{
            needs(x);
            passthrough(x).needs();
            needs([x]);
            require_type::<T>();
            need_element([x]);
        }}
        fn projected<T:Source>(x:T::Item) where T::Item: Marker {{ needs(x); needs([x]); }}
        fn overloaded<T>(x:T) {{ pick(x); }}
        fn pick<T: Marker>(x:T) {{}}
        fn pick<T>(x:T) {{}}
    "
        ),
        path,
    )
    .unwrap();
}

#[test]
fn associated_equalities_are_available_to_generic_callers() {
    let path = Path::new("equalities.rusk");
    let defs = "
        trait Source { type Item; }
        trait Marker {}
        impl Marker for Int {}
        impl<T: Marker> Marker for Vec<T> {}
        fn needs<U: Marker>(x: U) {}
    ";
    transpile(
        &format!(
            "{defs}
        fn fixed<T: Source<Item=Int>>(x: T::Item) {{ needs(x); needs([x]); }}
        fn generic<T: Source<Item=U>, U: Marker>(x: T::Item) {{ needs(x); }}
    "
        ),
        path,
    )
    .unwrap();
    let e = transpile(
        &format!(
            "{defs}
        fn fixed<T: Source<Item=Bool>>(x: T::Item) {{ needs([x]); }}
    "
        ),
        path,
    )
    .unwrap_err();
    assert!(e.contains("cannot prove trait requirement"), "{e}");
}

#[test]
fn derive_expands_diamonds_once_and_checks_explicit_requests() {
    let path = Path::new("derive.rusk");
    let defs = "
        trait Base { fn enabled(self) -> Bool {return true;} }
        trait Left: Base {}
        trait Right: Base {}
        trait Both: Left + Right {}
    ";
    transpile(
        &format!(
            "{defs}
        #[derive(Both, Base)] struct Boxed<T> {{ value: T; }}
        #[derive(Both)] enum State {{ On, Off }}
        impl Base for State {{ fn enabled(self) -> Bool {{return false;}} }}
        fn test<T: Both>(x:T) -> Bool {{return x.enabled();}}
        wt test(Boxed::<Int> {{value: 1}}), test(State::On);
    "
        ),
        path,
    )
    .unwrap();
    for (body, reason) in [
        ("#[derive(Missing)] struct A {}", "unknown trait 'Missing'"),
        ("#[derive(Base,Base)] struct A {}", "duplicate derive"),
        (
            "#[derive(Both,Base)] struct A {} impl Base for A {}",
            "overlapping implementations",
        ),
        (
            "trait Req { fn f(self); } #[derive(Req)] struct A {}",
            "missing required item",
        ),
        (
            "trait Generic<T> {} #[derive(Generic)] struct A {}",
            "parameterized trait",
        ),
    ] {
        let e = transpile(&format!("{defs} {body}"), path).unwrap_err();
        assert!(e.contains(reason), "{body}: {e}");
    }
}

#[test]
fn structural_equality_uses_field_bounds_and_separates_float() {
    let path = Path::new("eq.rusk");
    let defs = "
        fn total<T: Eq>(x:T) -> Bool {return x.eq(x);}
        fn partial<T: PartialEq>(x:T) -> Bool {return x.eq(x);}
        #[derive(Eq)] struct Cell<T> { x:T; }
    ";
    transpile(
        &format!(
            "{defs}
        #[derive(PartialEq)] struct Wrapper {{ x: Float; }}
        #[derive(Eq)] enum Tree {{ Leaf(Int), Branch(Vec<Tree>) }}
        wt partial(1.5), partial(Cell::<Float>{{x:1.5}}), total((true,1)), total(Tree::Leaf(7));
    "
        ),
        path,
    )
    .unwrap();
    for (body, reason) in [
        ("wt total(1.5);", "trait requirement 'Eq'"),
        (
            "wt total(Cell::<Float>{x:1.5});",
            "implementation requires 'Eq'",
        ),
        (
            "#[derive(Eq)] struct FloatKey { x: Float; }",
            "unsatisfied concrete requirement 'Eq'",
        ),
        (
            "#[derive(Eq)] enum FloatKey { Value(Float) }",
            "unsatisfied concrete requirement 'Eq'",
        ),
        ("impl Eq for Float {}", "cannot implement a standard trait"),
        ("struct Key {} impl Eq for Key {}", "requires 'PartialEq'"),
    ] {
        let e = transpile(&format!("{defs} {body}"), path).unwrap_err();
        assert!(e.contains(reason), "{body}: {e}");
    }
}

#[test]
fn equality_requires_declared_bounds_in_unused_bodies() {
    let path = Path::new("generic_eq.rusk");
    for bad in [
        "fn bad<T>(a:T,b:T)->Bool {return a==b;}",
        "fn bad<T>(a:T,b:T)->Bool {return [a]!=[b];}",
        "fn bad<T>(xs:Vec<T>)->Bool {return xs[0]==xs[1];}",
        "fn bad<T>(xs:Vec<T>,x:T)->Bool {return contains(xs,x);}",
    ] {
        let e = transpile(bad, path).unwrap_err();
        assert!(e.contains("PartialEq") && e.contains("bad"), "{bad}: {e}");
    }
    transpile(
        "fn same<T:Eq>(a:T,b:T)->Bool {return a==b;}
        fn diff<T:PartialEq>(a:T,b:T)->Bool {return [a]!=[b];}
        wt same(1,2),diff(1.5,2.5);",
        path,
    )
    .unwrap();
}

#[test]
fn concrete_equality_checks_explicit_implementations() {
    let path = Path::new("explicit_eq.rusk");
    for source in [
        "struct Token {} wt Token() == Token();",
        "struct Token {} fn __eq__(a: Token,b: Token)->Bool{return true;} wt Token() != Token();",
        "struct Token {} wt Some(Token()) == Some(Token());",
        "struct Token {} wt (Token(),1) == (Token(),2);",
    ] {
        let e = transpile(source, path).unwrap_err();
        assert!(
            e.contains("trait requirement 'PartialEq'") && e.contains("Token"),
            "{source}: {e}"
        );
    }
    let source = "struct Token {} impl PartialEq for Token {fn eq(self,b:Self)->Bool{return true;}}
        fn __eq__(a: Token,b: Token)->Bool{return false;}
        fn __ne__(a: Token,b: Token)->Bool{return true;}
        wt Token()==Token(), Token()!=Token();";
    transpile(source, path).unwrap();
}

#[test]
fn ordering_requires_declared_bounds_in_unused_bodies() {
    let path = Path::new("order.rusk");
    for (bad, required) in [
        ("fn bad<T>(a:T,b:T)->Bool{return a<b;}", "T: PartialOrd"),
        ("fn bad<T>(a:T)->Bool{return 0<=a;}", "T: PartialOrd"),
        ("fn bad<T>(a:T)->Bool{return a==0;}", "T: PartialEq"),
        (
            "fn bad<T>(a:Vec<T>)->Bool{return a[0]>=a[1];}",
            "T: PartialOrd",
        ),
        (
            "fn bad<T:PartialOrd>(a:T,b:T)->Ordering{return a<=>b;}",
            "T: Ord",
        ),
        ("fn bad<T>(a:Vec<T>){sort(a);}", "T: Ord"),
        ("fn bad<T>(a:Vec<T>){a.sort();}", "T: Ord"),
        ("fn bad<T>(a:Vec<T>){argsort(a);}", "T: Ord"),
    ] {
        let e = transpile(bad, path).unwrap_err();
        assert!(
            e.contains("order.rusk:1:") && e.contains(required) && e.contains("bad"),
            "{bad}: {e}"
        );
    }
    transpile(
        "fn ordered<T:Ord>(a:T,b:T)->Bool {return a<=b && (a<=>b)!=Ordering::Greater;}
         fn partial<T:PartialOrd>(a:T,b:T)->Bool{return [a]<[b];}
         fn sort_values<T:Ord>(xs:Vec<T>)->Vec<T>{xs.sort();return xs;}
         wt ordered(1,2),partial(1.0,2.0),sort_values([2,1]);",
        path,
    )
    .unwrap();
}

#[test]
fn derived_order_checks_fields_and_manual_parent_contracts() {
    let path = Path::new("derive_order.rusk");
    for (source, reason) in [
        (
            "#[derive(Ord)] struct Bad{x:Float;}",
            "unsatisfied concrete requirement 'Ord'",
        ),
        (
            "#[derive(Ord)] struct Key<T>{x:T;} let k=Key::<Float>{x:1.0};wt k<=>k;",
            "implementation requires 'Ord'",
        ),
        (
            "#[derive(PartialOrd)] struct Key<T>{x:T;} impl<T> PartialEq for Key<T>{fn eq(self,b:Self)->Bool{return true;}}",
            "requires a handwritten PartialOrd",
        ),
        (
            "#[derive(Ord)] struct Key{x:Int;} impl PartialOrd for Key{fn partial_cmp(self,b:Self)->Option<Ordering>{return None;}}",
            "requires a handwritten Ord",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(
            message.contains("derive_order.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
}

#[test]
fn derived_default_requires_only_stored_field_defaults() {
    let path = Path::new("derive_default.rusk");
    for (source, reason) in [
        (
            "#[derive(Default)] enum Side{Left,Right}",
            "implement Default to choose a variant",
        ),
        (
            "struct O{x:Int;} #[derive(Default)] struct W<T>{value:T;} let bad=W::<O>::default();",
            "trait requirement 'Default' not satisfied",
        ),
        (
            "struct O{x:Int;} #[derive(Default)] struct W{value:O;}",
            "unsatisfied concrete requirement 'Default'",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(
            message.contains("derive_default.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
    transpile("struct O{x:Int;} #[derive(Default)] struct W<T>{a:Vec<T>;b:Option<T>;c:(Bool,Int);} let ok=W::<O>::default();",path).unwrap();
}

#[test]
fn explicit_copy_requires_a_matching_trait_impl() {
    let path = Path::new("copy.rusk");
    for (source, reason) in [
        (
            "impl Copy for Int {}",
            "cannot implement a standard trait for a foreign type",
        ),
        (
            "struct A{x:Int;} fn __copy__(a:A)->A{return a;} let a=A{x:1}; let b=copy(a);",
            "trait requirement 'Copy' not satisfied",
        ),
        (
            "fn unused<T>(x:T)->T{return copy(x);}",
            "cannot prove trait requirement 'T: Copy'",
        ),
        (
            "struct A{} impl Copy for A{fn copy(self)->Int{return 1;}}",
            "trait 'Copy' expects A, got Int",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(
            message.contains("copy.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
}

#[test]
fn trait_method_returning_unit_can_omit_the_result_type_on_either_side() {
    let path = Path::new("unit.rusk");
    transpile(
        "trait A{fn f(self); fn g(self)->Unit;} impl A for Int{fn f(self)->Unit{} fn g(self){}}",
        path,
    )
    .unwrap();
    let message = transpile(
        "trait A{fn f(self)->Int;} impl A for Int{fn f(self){}}",
        path,
    )
    .unwrap_err();
    assert!(message.contains("expects Int, got Unit"), "{message}");
}

#[test]
fn expected_result_selects_only_implementations_of_the_same_trait() {
    let path = Path::new("result.rusk");
    let definitions = "
        trait Render<T> {fn render(self)->T;}
        impl Render<Int> for Bool {fn render(self)->Int{return Int(self);}}
        impl Render<Str> for Bool {fn render(self)->Str{return Str(self);}}
    ";
    transpile(
        &format!(
            "{definitions}
        fn show<S: Render<T>, T>(x:S)->T {{return x.render();}}
        let n:Int=show(true); let s:Str=false.render(); wt n,s;"
        ),
        path,
    )
    .unwrap();
    for source in [
        "wt true.render();",
        "trait Other {fn render(self)->Char;} impl Other for Bool {fn render(self)->Char{return 'x';}} let n:Int=true.render();",
    ] {
        let msg = transpile(&format!("{definitions}{source}"), path).unwrap_err();
        assert!(msg.contains("ambiguous call to 'render'"), "{msg}");
    }
}

#[test]
fn conversions_check_the_destination_before_instantiation() {
    let path = Path::new("conversion.rusk");
    for (source, reason) in [
        ("fn bad<T>(x:T){wt Bool(x);}", "requires 'T: Into<Bool>'"),
        (
            "fn bad<T:Into<Int>>(x:T){wt Str(x);}",
            "requires 'T: Into<Str>'",
        ),
        ("fn bad<S,T>(x:S)->T{return T(x);}", "requires 'S: Into<T>'"),
        (
            "fn bad<T>(x:T){wt Int::from(x);}",
            "cannot prove trait requirement 'T: Into<Int>'",
        ),
        (
            "struct X{n:Int;} wt Int(X{n:2});",
            "trait requirement 'Into<Int>' not satisfied for X",
        ),
        ("wt true.into();", "ambiguous call to 'into'"),
        (
            "wt Int::from(Some(1));",
            "trait requirement 'Into' not satisfied",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(message.contains(reason), "{source}: {message}");
    }
}

#[test]
fn inferred_associated_arguments_retain_the_callers_requirements() {
    let path = Path::new("associated.rusk");
    let defs = "
        trait Source {type Item; fn get(self)->Self::Item;}
        trait Allowed {}
        fn take<S:Source<Item=T>, T:Allowed>(s:S)->T{return s.get();}
    ";
    transpile(
        &format!("{defs} fn outer<S:Source>(x:S) where S::Item:Allowed {{take(x);}}"),
        path,
    )
    .unwrap();
    for (source, reason) in [
        ("fn outer<S:Source<Item=T>,T>(x:S){take(x);}", "T: Allowed"),
        ("fn outer<S:Source>(x:S){take(x);}", "S::Item: Allowed"),
        (
            "fn outer<S:Source<Item=Bool>>(x:S){take::<S,Int>(x);}",
            "cannot prove trait requirement",
        ),
    ] {
        let msg = transpile(&format!("{defs}{source}"), path).unwrap_err();
        assert!(msg.contains(reason), "{msg}");
    }
}

#[test]
fn inherited_self_types_are_checked_before_specialization() {
    let path = Path::new("inherited_item.rusk");
    let source = "
        trait Base { type Item; }
        trait Child: Base { fn read_item(self) -> Self::Item; }
        impl Child for Int { fn read_item(self) -> Bool { return true; } }
        impl Base for Int { type Item = Int; }
    ";
    let e = transpile(source, path).unwrap_err();
    assert!(e.contains("expects Int, got Bool"), "{e}");
    let source = "
        trait First {type Item;}
        trait Second {type Item;}
        trait Both: First + Second { fn data(self) -> Self::Item; }
        impl First for Int {type Item = Int;}
        impl Second for Int {type Item = Int;}
        impl Both for Int {fn data(self) -> Self::Item {return 0;}}
    ";
    let e = transpile(source, path).unwrap_err();
    assert!(e.contains("ambiguous associated type 'Self::Item'"), "{e}");
}

#[test]
fn associated_bindings_follow_only_the_named_trait_parents() {
    let defs = "
        trait Base { type Item; }
        trait Child: Base { fn put(self, x: Self::Item); }
        trait Other { type Item; }
        trait Both: Child + Other {}
        trait Empty {}
        impl Base for Int { type Item = Int; }
        impl Child for Int { fn put(self, x: Int) {} }
    ";
    let good = format!("{defs} fn accept<S: Child<Item=Int>>(s:S) {{ s.put(1); }}");
    transpile(&good, Path::new("binding.rusk")).unwrap();
    for (body, reason) in [
        (
            "fn reject<S:Child<Item=Int>>(s:S){s.put(true);}",
            "expects Int, got Bool",
        ),
        (
            "fn check<T: Child<Item=Bool>>(x:T){} check(1);",
            "does not match the required binding",
        ),
        (
            "fn check<T: Both<Item=Int>>(x:T){}",
            "ambiguous associated type 'Item'",
        ),
        (
            "fn check<T: Base + Empty<Item=Int>>(x:T){}",
            "unknown associated type 'Item' on 'Empty'",
        ),
    ] {
        let err = transpile(&format!("{defs} {body}"), Path::new("binding.rusk")).unwrap_err();
        assert!(err.contains(reason), "{err}");
    }
}

#[test]
fn abstract_method_calls_check_keyword_names_arity_and_types() {
    let declaration =
        "trait Scale { fn scale(self, n:Int, *, factor:Int, flag:Bool=false) -> Int; }";
    for (args, reason) in [
        ("1, flag: true, factor: false", "expects Int, got Bool"),
        ("1, factor: 2, flag: 3", "expects Bool, got Int"),
        (
            "1, factor: 2, flags: true",
            "unknown named argument 'flags'",
        ),
        ("1, flag: true", "missing required named argument 'factor'"),
        ("1, 2, factor: 3", "wrong number of positional arguments"),
    ] {
        let code = format!("{declaration} fn check<T:Scale>(x:T){{x.scale({args});}}");
        let error = transpile(&code, Path::new("abstract_arguments.rusk")).unwrap_err();
        assert!(error.contains(reason), "{args}: {error}");
    }
}

#[test]
fn associated_function_argument_types_checked_without_instantiation() {
    let src = "trait Build { fn build(n:Int, *, factor:Int=1)->Self; }
        fn invalid<T:Build>() -> T { return T::build(3, factor:false); }";
    let message = transpile(src, Path::new("associated_call.rusk")).unwrap_err();
    assert!(message.contains("expects Int, got Bool"), "{message}");
}

#[test]
fn abstract_methods_infer_their_own_parameters_and_enforce_bounds() {
    let defs = "trait Mark {}
        trait Pick {
            fn pick<U>(self, a:U, b:U) -> U;
            fn marked<V:Mark>(self, v:V) -> V;
            fn nested(self, v:Vec<Self>) -> Vec<Self>;
            fn make(x:Int) -> Int;
        }";
    for (body, reason) in [
        (
            "fn bad<T:Pick>(t:T){t.pick::<Bool>(1,2);}",
            "expects Bool, got Int",
        ),
        (
            "fn bad<T:Pick>(t:T){t.pick::<1>(1,2);}",
            "wrong argument kind",
        ),
        (
            "fn bad<T:Pick>(t:T){t.pick::<Int,Int>(1,2);}",
            "expected 1 generic arguments",
        ),
        (
            "fn bad<T:Pick>()->Bool{return T::make(1);}",
            "expects Bool, got Int",
        ),
        (
            "fn bad<T:Pick>(t:T){t.pick(1,false);}",
            "expects Int, got Bool",
        ),
        (
            "fn bad<T:Pick>(t:T)->Bool{return t.pick(1,2);}",
            "expects Bool, got Int",
        ),
        (
            "fn bad<T:Pick,U>(t:T,u:U){t.marked(u);}",
            "requirement 'U: Mark'",
        ),
        (
            "fn bad<T:Pick>(t:T){t.nested([true]);}",
            "expects Vec<T>, got Vec<Bool>",
        ),
        (
            "fn bad<T:Pick>(t:T)->Vec<Int>{return t.nested([t]);}",
            "expects Vec<Int>, got Vec<T>",
        ),
    ] {
        let err = transpile(&format!("{defs} {body}"), Path::new("member.rusk")).unwrap_err();
        assert!(err.contains(reason), "{body}: {err}");
    }
    let ok = "fn good<T:Pick,U:Mark>(t:T,u:U)->U {return t.pick(t.marked(u), u);}";
    transpile(&format!("{defs} {ok}"), Path::new("member.rusk")).unwrap();
}

#[test]
fn implementation_methods_cannot_strengthen_generic_requirements() {
    let decl = "trait Transform { fn id<U:PartialEq>(self, x:U) -> U; }";
    for bound in ["<V:Ord>(self,x:V) -> V", "<V>(self,x:V) -> V where V: Ord"] {
        let src = format!("{decl} impl Transform for Int {{ fn id{bound} {{ return x; }} }}");
        let err = transpile(&src, Path::new("stronger.rusk")).unwrap_err();
        assert!(err.contains("adds requirement 'Ord'"), "{err}");
        assert!(err.contains("trait method declared here"), "{err}");
    }
    let src = format!(
        "{decl} impl Transform for Int {{ fn id<V>(self,x:V) -> V where V: PartialEq {{ return x; }} }}"
    );
    transpile(&src, Path::new("same.rusk")).unwrap();
    let src = "trait Tag { fn tag<N:Int>(self); }
        impl Tag for Int { fn tag<N:Bool>(self) {} }";
    let err = transpile(src, Path::new("kind.rusk")).unwrap_err();
    assert!(err.contains("incompatible declaration"), "{err}");
}

#[test]
fn writing_a_method_result_through_two_projections_needs_a_bound() {
    let code = "trait Value { type Item; fn value(self) -> Self::Item; }
        trait Container { type Element: Value; fn element(self) -> Self::Element; }
        fn inspect<C:Container>(c:C) { wt c.element().value(); }";
    let err = transpile(code, Path::new("nested_write.rusk")).unwrap_err();
    assert!(err.contains("C::Element::Item: Writable"), "{err}");
}

#[test]
fn known_types_in_unused_functions_must_match() {
    for (src, why) in [
        ("fn f<T>(x:T)->T{return 1;}", "expects T, got Int"),
        ("fn f<T>(x:T)->Bool{return x;}", "expects Bool, got T"),
        ("fn f<T>(x:T){let b:Bool=1;}", "expects Bool, got Int"),
        ("fn f<T>(x:T){x=false;}", "expects T, got Bool"),
        ("fn f<T>(x:T)->Vec<T>{return [x,1];}", "expects T, got Int"),
        ("fn f<T>(x:T)->Int{return {};}", "expects Int, got Unit"),
    ] {
        let err = transpile(src, Path::new("known_type.rusk")).unwrap_err();
        assert!(err.contains(why), "{src}: {err}");
    }
    let ok = "fn f<T>(x:T)->[T;2]{return [x,x];} fn g<T>(x:T)->Array<T>{return [x;3];}";
    transpile(ok, Path::new("array_hint.rusk")).unwrap();
}

#[test]
fn generic_record_fields_keep_their_argument_types_before_specialization() {
    let path = Path::new("field.rusk");
    let defs = "struct Slot<T>{value:T;} struct Boxed<U>{inner:Slot<U>;}";
    for (body, reason) in [
        (
            "fn get<T>(x:Boxed<T>)->Bool{return x.inner.value;}",
            "expects Bool, got T",
        ),
        (
            "fn put<T>(ref x:Boxed<T>){x.inner.value=1;}",
            "expects T, got Int",
        ),
        (
            "fn new<T>()->Slot<T>{return Slot::<T>{value:true};}",
            "expects T, got Bool",
        ),
        (
            "fn unpack<T>(x:Slot<T>){if let Slot::<T>{value}=x {wt value;}}",
            "Writable",
        ),
        (
            "struct Two<T>{first:T;value:T;}fn missing<T>(a:T){let x=Two::<T>{first:a};}",
            "missing field 'value'",
        ),
        (
            "fn twice<T>(a:T){let x=Slot::<T>{value:a,value:a};}",
            "duplicate initializer for 'value'",
        ),
        (
            "fn hidden<T>(x:FoldableArray<T,Int>){wt x.size;}",
            "fields of 'FoldableArray' are private",
        ),
        (
            "fn abstract_field<T>(x:T){wt x.value;}",
            "T has no field 'value'",
        ),
        (
            "fn scoped<T>(x:T){{struct T{value:Int;} let a:T=T{value:1};wt a.value;}wt x.value;}",
            "T has no field 'value'",
        ),
        ("fn show<T>(x:Slot<T>){wt x.value;}", "Writable"),
        (
            "fn bad<T>(x:Slot<T>){wt x.missing;}",
            "unknown field 'missing'",
        ),
    ] {
        let error = transpile(&format!("{defs} {body}"), path).unwrap_err();
        assert!(error.contains(reason), "{body}: {error}");
    }
    transpile(
        &format!("{defs} fn get<T>(x:Boxed<T>)->T{{return x.inner.value;}}"),
        path,
    )
    .unwrap();
}

#[test]
fn unused_free_calls_preserve_rigid_parameter_types() {
    let path = Path::new("rigid.rusk");
    for src in [
        "fn take(x:Int){} fn bad<T>(x:T){take(x);}",
        "fn take<U>(a:U,b:U){} fn bad<T>(x:T){take(1,x);}",
        "fn take<U>(*,a:U){} fn bad<T>(x:T){take::<Int>(a:x);}",
    ] {
        let message = transpile(src, path).unwrap_err();
        assert!(
            message.contains("expects Int, got T") && message.contains("of 'take' declared here"),
            "{message}"
        );
    }
    transpile(
        "fn take(x:Int){} fn take<U>(x:U){} fn ok<T>(x:T){take(x);}",
        path,
    )
    .unwrap();
}

#[test]
fn generic_result_must_hold_for_abstract_arguments() {
    let src = "fn choose<T,U>(x:T,y:U)->Int { return 9; }
        fn choose<T>(x:T,y:Int)->Str { return \"chosen\"; }
        fn via<A,B>(a:A,b:B)->Str { return choose(a,b); }";
    let err = transpile(src, Path::new("generic_overload.rusk")).unwrap_err();
    assert!(err.contains("expects Str, got Int"), "{err}");
}

#[test]
fn unused_generic_methods_require_applicable_receiver_bounds() {
    let path = Path::new("receiver.rusk");
    let err = transpile("fn bad<T>(x:T){x.no_such_method();}", path).unwrap_err();
    assert!(err.contains("unknown member 'no_such_method'"), "{err}");
    let prelude = "trait Ready {} struct Boxed<T>{ value:T; }
        impl<T:Ready> Boxed<T> { fn check(self)->Int {return 1;} }";
    let err = transpile(
        &format!("{prelude} fn bad<T>(x:Boxed<T>){{x.check();}}"),
        path,
    )
    .unwrap_err();
    assert!(err.contains("T: Ready"), "{err}");
    transpile(
        &format!("{prelude} fn ok<T:Ready>(x:Boxed<T>)->Int{{return x.check();}}"),
        path,
    )
    .unwrap();
}

#[test]
fn symbolic_method_priority_considers_only_satisfied_bounds() {
    let src = "trait Ready {} struct Boxed<T>{value:T;}
        impl<T:Ready> Boxed<T> {fn check(self)->Int{return 1;}}
        fn check<T>(x:Boxed<T>)->Bool{return false;}
        fn fallback<T>(x:Boxed<T>)->Bool{return x.check();}
        fn inherent<T:Ready>(x:Boxed<T>)->Int{return x.check();}
        impl Ready for Int {}
        let b=Boxed::<Int>{value:1};
        wt fallback(b), inherent(b);";
    transpile(src, Path::new("priority.rusk")).unwrap();
}

#[test]
fn callable_constraint_is_required_and_reserved_for_function_values() {
    let path = Path::new("callable.rusk");
    for src in [
        "fn bad<F>(f:F){f(1);}",
        "fn bad<F>(f:F){let g=f;g(1);}",
        "fn bad<F>(f:F,x:Int){x.f();}",
        "struct Handler<F>{cb:F;} fn bad<F>(h:Handler<F>){h.cb(1);}",
        "fn use_fn<F:Callable>(f:F){} fn bad<T>(x:T){use_fn(x);}",
    ] {
        let msg = transpile(src, path).unwrap_err();
        assert!(msg.contains(": Callable"), "{msg}");
    }
    let msg = transpile("struct Fake{} impl Callable for Fake{}", path).unwrap_err();
    assert!(msg.contains("only functions and closures"), "{msg}");
    transpile(
        "fn twice<F:Callable>(f:F,x:Int)->Int{return f(f(x));}
        fn inc(x:Int)->Int{return x+1;} let n=2;
        wt twice(inc,3), twice((x:Int)=>x+n,3);",
        path,
    )
    .unwrap();
}

#[test]
fn trait_paths_disambiguate_methods_and_require_the_selected_bound() {
    let prelude = "trait Left {fn read_it(self)->Int;} trait Right {fn read_it(self)->Int;}
        impl Left for Int {fn read_it(self)->Int{return self;}}
        impl Right for Int {fn read_it(self)->Int{return 0;}}";
    let path = Path::new("provider.rusk");
    for (body, expected) in [
        ("fn bad<T:Left>(x:T){Right::read_it(x);}", "T: Right"),
        ("wt Right::read_it(true);", "no method 'Right::read_it'"),
        ("wt Left::read_it();", "positional receiver"),
        (
            "fn bad<T:Left+Right>(x:T){x.read_it();}",
            "ambiguous method",
        ),
    ] {
        let message = transpile(&format!("{prelude} {body}"), path).unwrap_err();
        assert!(message.contains(expected), "{message}");
    }
    transpile(
        &format!(
            "{prelude} fn ok<T:Left+Right>(x:T){{wt Left::read_it(x),Right::read_it(x);}} ok(1);"
        ),
        path,
    )
    .unwrap();
}

#[test]
fn builtin_results_keep_generic_obligations_before_instantiation() {
    let path = Path::new("builtin_bounds.rusk");
    for (body, bound) in [
        ("let a=[x]; a.push(1);", "expects T, got Int"),
        ("let a=[x]; a.push::<Int>(x);", "expects Int, got T"),
        ("let y=Some::<Int>(x);", "expects Int, got T"),
        ("let y=Some(x).unwrap::<Int>();", "expects Int, got T"),
        ("let z=[x].contains();", "expects 2 positional arguments"),
        (r#"let z="text".contains(x);"#, "expects Char or Str, got T"),
        ("wt Some(x)?!;", "Writable"),
        ("wt Some(x).unwrap();", "Writable"),
        ("wt None::<T>() ?? x;", "Writable"),
        ("let a = [x]; wt a.pop();", "Writable"),
        ("let a = [x]; let y = a.pop_back(); let z = y + y;", "Add"),
    ] {
        let msg = transpile(&format!("fn bad<T>(x:T) {{ {body} }}"), path).unwrap_err();
        assert!(msg.contains(bound), "{body}: {msg}");
    }
    transpile(
        "fn ok<T:Writable>(x:T){let a=[x]; wt Some(a.pop())?!;} ok(1);",
        path,
    )
    .unwrap();
}

#[test]
fn empty_literals_use_associated_equalities_before_defaulting() {
    let path = Path::new("empty_literals.rusk");
    transpile(
        r#"trait Elements { type Element; }
           impl<T> Elements for Vec<T> { type Element = T; }
           fn pick<S: Elements<Element = T>, T>(s:S, x:T)->T {return x;}
           let a: Str = pick([], "ok");
           let b = pick([[true]], []);
           let c = pick([[[]]], []);
           wt a, b, c;"#,
        path,
    )
    .unwrap();
    let msg = transpile(
        "fn bad<S: SequenceMut<Int>>(ref s:S){} let s=readonly_slice(slice([1])); bad(s);",
        path,
    )
    .unwrap_err();
    assert!(msg.contains("trait requirement 'SequenceMut'"), "{msg}");
}

#[test]
fn comparison_bounds_do_not_unify_distinct_rigid_parameters() {
    let path = Path::new("comparison_types.rusk");
    for expr in [
        "x==y",
        "x==true",
        "x<y",
        "x<=x<y",
        "x<=>y",
        "[x].any(v=>v==y)",
    ] {
        let code = format!("fn unused<T:Ord,U:Ord>(x:T,y:U){{let b={expr};}}");
        let diagnostic = transpile(&code, path).unwrap_err();
        assert!(
            diagnostic.contains("requires operands of the same type"),
            "{expr}: {diagnostic}"
        );
    }
    transpile(
        "fn same<T:PartialEq>(x:T,y:T)->Bool{return x==y;} wt same(1,2);",
        path,
    )
    .unwrap();
}

#[test]
fn rejects_impossible_calls_even_in_unused_generics() {
    let path = Path::new("call_shape.rusk");
    for (statement, expected) in [
        ("a.no_such_method();", "undefined function 'no_such_method'"),
        ("let b=missing(x);", "undefined function 'missing'"),
        ("a.sort::<T>();", "no matching specialization of 'sort'"),
        (
            "let b=a.find::<T>(x);",
            "no matching specialization of 'find'",
        ),
        ("let b=Some::<T,Int>(x);", "invalid arguments to 'Some'"),
        ("let b=Some(x,x);", "invalid arguments to 'Some'"),
        (
            "let b=Some(x).is_some::<T,Int>();",
            "invalid arguments to 'is_some'",
        ),
        ("let b=None::<T>(x);", "invalid arguments to 'None'"),
    ] {
        let code = format!("fn unused<T>(x:T){{let a=[x]; {statement}}}");
        let error = transpile(&code, path).unwrap_err();
        assert!(error.contains(expected), "{statement}: {error}");
    }
    transpile("fn ok<T:Ord>(x:T){let a=[x]; a.sort::<Vec<T>,T>(); let b=Some::<T>(x); wt b.is_some::<T>();} ok(3);", path).unwrap();
}

#[test]
fn generic_lambda_tails_follow_control_flow() {
    let path = Path::new("generic_flow.rusk");
    for body in [
        "if flag{return a;}else{return x;};",
        "if flag{return a;}else{return x;};false",
        "while true {return a;}",
        "if true{return a;}else{};",
        "match flag {true=>{return a;},false=>{return x;},};",
        "if flag{return a;}else{return x;}",
        "while true {if flag {break;} return a;} x",
    ] {
        let source = format!(
            "fn f<T:Writable>(x:T,flag:Bool){{let g=(a:T)=>{{{body}}};wt g(x);}}f(1,true);"
        );
        transpile(&source, path).unwrap_or_else(|e| panic!("{body}: {e}"));
    }
    for body in [
        "if flag{return a;}else{};",
        "while true {if flag {break;} return a;} false",
        "while flag {return a;} false",
        "if flag{return a;}else{let h=()=>{return 1;};};false",
    ] {
        let source = format!("fn unused<T>(flag:Bool){{let g=(a:T)=>{{{body}}};}}");
        let err = transpile(&source, path).unwrap_err();
        assert!(err.contains("expects T, got"), "{body}: {err}");
    }
    let err=transpile("fn f<T>(x:T,flag:Bool){let z=[x].map(y=>{if flag{return y;}else{return x;};}).map(z=>z+z);}",path).unwrap_err();
    assert!(err.contains("T: Add<T>"), "{err}");
}

#[test]
fn unused_generics_resolve_names_and_check_builtin_arguments() {
    let path = Path::new("generic_names.rusk");
    for (stmt, expected) in [
        ("wt missing;", "undefined variable 'missing'"),
        ("struct Local {v:Missing;}", "unknown type 'Missing'"),
        ("enum Local {V(Missing)}", "unknown type 'Missing'"),
        ("let z=Option::Missing(x);", "unknown enum variant"),
        ("let b=missing;", "undefined variable 'missing'"),
        ("missing=x;", "undefined variable 'missing'"),
        ("let z=[x].map(y=>no_var);", "undefined variable 'no_var'"),
        ("let z=Missing {v:x};", "unknown type 'Missing'"),
        ("let z=Missing::foo(x);", "unknown type 'Missing'"),
        ("let z:Vec<Missing>=[x];", "unknown type 'Missing'"),
        ("let z=Some::<Missing>(x);", "unknown type 'Missing'"),
        ("let z=Some::<3>(x);", "expected a type"),
        ("let z=None::<false>();", "expected a type"),
        ("let z=Some(x).is_some::<3>();", "expected a type"),
        ("let z=a.pop::<3>();", "expected a type"),
        ("let z=a.len::<3>();", "expected a type"),
        ("let z=Int::<T>(1);", "no matching specialization"),
        ("let z=Int(1,2);", "zero or one argument"),
        (
            "fn id(y:T)->T{return y;}let z=id::<Int>(x);",
            "does not take type arguments",
        ),
        (
            "let id=(y:T)=>y;let z=id::<Int>(x);",
            "does not take type arguments",
        ),
    ] {
        let src = format!("fn unused<T>(x:T){{let a=[x];{stmt}}}");
        let err = transpile(&src, path).unwrap_err();
        assert!(err.contains(expected), "{stmt}: {err}");
    }
    transpile("fn ok<T,N:Int>(x:T)->T{let a=[x;N];let n=Int();let y=None::<T>();return Some::<T>(a.pop::<T>())?!;} wt ok::<Int,2>(3);",path).unwrap();
}

#[test]
fn generic_lambda_returns_preserve_constraints_and_scope() {
    let path = Path::new("lambda_returns.rusk");
    for (stmt, expected) in [
        ("let z=[x].map(y=>{return y;}).map(z=>z+z);", "T: Add<T>"),
        (
            "let z=[x].map(y=>{return y;}).to_vec();wt z[0];",
            "T: Writable",
        ),
        ("let f=(a:T)=>{return a;}; wt f(x);", "T: Writable"),
        ("fn id(y:T)->T{return y;} wt id(x);", "T: Writable"),
        (
            "fn id(y:T)->T{return y;} let z=[x].map(id).map(y=>y+y);",
            "T: Add<T>",
        ),
        (
            "fn id(y:T)->T{return y;} let z=id(true);",
            "expects T, got Bool",
        ),
        ("let z=[x].filter(y=>{return y;});", "T: Truth"),
        ("let z=[x].filter(y=>{return 1.2;});", "Float: Truth"),
        (
            "let z=[x].map(y=>{if flag {return y;}else{return x;}}).fold(x,(a,b)=>a+b);",
            "T: Add<T>",
        ),
        (
            "let f=(a:T)=>{if flag {return a;}else{return true;}};",
            "expects T, got Bool",
        ),
        (
            "let f=(a:T)=>{if flag {return a;}else{}; false};",
            "expects T, got Bool",
        ),
        (
            "let f=(a:T)=>{let g=(b:Bool)=>{return b;}; return a;}; wt f(x);",
            "T: Writable",
        ),
    ] {
        let code = format!("fn unused<T>(x:T,flag:Bool){{{stmt}}}");
        let err = transpile(&code, path).unwrap_err();
        assert!(err.contains(expected), "{stmt}: {err}");
    }
    transpile(
        "fn ok<T:Add<T,Output=T>>(x:T,flag:Bool)->T{
        fn id(y:T)->T {return y;}
        let f=(a:T)=>{let g=(b:Bool)=>{return b;}; if g(flag) {return id(a);}else{x}};
        return [x].map(y=>{return f(y);}).fold(x,(a,b)=>{return a+b;});
    } wt ok(3,true);",
        path,
    )
    .unwrap();
}

#[test]
fn generic_overloads_reject_incompatible_argument_shapes() {
    let path = Path::new("generic_shapes.rusk");
    for (stmt, expected) in [
        ("let z=a.front();", "no matching overload of 'front'"),
        ("let z=back(a);", "no matching overload of 'back'"),
        ("let f=front;let z=f(a);", "no matching overload of 'front'"),
        ("let z=[a].map(front);", "no matching overload of 'front'"),
        ("let z=x??x;", "no matching overload of '__coalesce_test__'"),
        ("let z=Some(x)??true;", "expects T, got Bool"),
        ("let z=a.pop()?!;", "expected Option"),
        ("let z=a.unwrap();", "expected Option"),
        ("let z=a.is_none();", "expected Option"),
        ("let z=take([x]);", "no matching overload of 'take'"),
        ("let z=take(Some([x]));", "no matching overload of 'take'"),
    ] {
        let code = format!(
            "fn take<U>(q:Option<Vec<Vec<U>>>)->Int{{return 0;}}
            fn unused<T>(x:T){{let a=[x]; {stmt}}}"
        );
        let err = transpile(&code, path).unwrap_err();
        assert!(err.contains(expected), "{stmt}: {err}");
    }
    transpile(
        "fn ok<T>(x:T)->T{let a=[Some(x)];let d=Deque([a.pop()?!]);return d.front();} wt ok(3);",
        path,
    )
    .unwrap();
    transpile(
        "fn front<U>(a:Vec<U>)->U{return a[0];} fn ok<T>(x:T)->T{return [x].front();} wt ok(3);",
        path,
    )
    .unwrap();
}

#[test]
fn checks_function_values_before_generic_specialization() {
    let path = Path::new("callback_values.rusk");
    for (statements, expected) in [
        (
            "let f=identity::<T,Int>; let bad=f(x);",
            "no matching function specialization",
        ),
        (
            "let z=[x].map(identity::<T,Int>);",
            "no matching function specialization",
        ),
        (
            "let z=[x].map(identity::<3>);",
            "no matching function specialization",
        ),
        ("assert(x);", "expects Bool, got T"),
        ("let id=(y:T)=>y; let bad=id(x)+x;", "T: Add<T>"),
        (
            "let id=(y:T)=>y; let z=[x].map(id).map(y=>y+y);",
            "T: Add<T>",
        ),
        (
            "let id=(y:T)=>y; let z=[x].map(id).to_vec(); wt z[0];",
            "Writable",
        ),
        ("let z=[x].map(identity).map(y=>y+y);", "T: Add<T>"),
        (
            "let f=identity; let z=[x].map(f).any(y=>y==y);",
            "T: PartialEq",
        ),
        (
            "let f=identity::<T>; let z=[x].map(f).map(y=>y+y);",
            "T: Add<T>",
        ),
        ("let f=(y:Int)=>y; let z=[x].map(f);", "expects Int, got T"),
        ("let f=(y:T)=>y; let z=[x].all(f);", "expects Bool, got T"),
    ] {
        let code = format!("fn identity<U>(x:U)->U{{return x;}} fn unused<T>(x:T){{{statements}}}");
        let error = transpile(&code, path).unwrap_err();
        assert!(error.contains(expected), "{statements}: {error}");
    }
    transpile("fn identity<U>(x:U)->U{return x;} fn ok<T:Add<T,Output=T>>(x:T){let f=identity; let a=[true].map(f).all(y=>y); let b=[x].map(f).map(y=>y+y).collect();} ok(1);", path).unwrap();
}

#[test]
fn checks_inferred_lambda_obligations_in_unused_definitions() {
    let path = Path::new("callback_bounds.rusk");
    for (expr, expected) in [
        ("[x].min_by_comp((a,b)=>a)", "T: Truth"),
        ("[x].map(y => y+y).collect()", "T: Add<T>"),
        ("[x].filter(y => y == y)", "T: PartialEq"),
        ("[x].any(y => y == x)", "T: PartialEq"),
        ("[x].all(y => y)", "expects Bool, got T"),
        ("[x].fold(x, (a,b) => a+b)", "T: Add<T>"),
        ("[x].scan(1, (a,b) => b)", "expects Int, got T"),
        ("[x].reduce((a,b) => a+b)", "T: Add<T>"),
        ("[x].filter(y=>true).map(y=>y+y)", "T: Add<T>"),
        ("[x].map(y=>y).filter(y=>y==x)", "T: PartialEq"),
        ("[x].map(y=>y).map(z=>z+z)", "T: Add<T>"),
        ("[x].map(y=>Some(y)).filter(z=>z?! == x)", "T: PartialEq"),
        ("[x].map((y:Int)=>y)", "expects T, got Int"),
    ] {
        let code = format!("fn unused<T>(x:T){{let a={expr};}}");
        let error = transpile(&code, path).unwrap_err();
        assert!(error.contains(expected), "{expr}: {error}");
    }
    for code in [
        "fn bad<T>(x:T){for v in [x].map(y=>y){wt v;}}",
        "fn bad<T>(x:T){wt [x].map(y=>y).collect();}",
    ] {
        let error = transpile(code, path).unwrap_err();
        assert!(error.contains("Writable"), "{error}");
    }
    let error = transpile(
        "fn f<S:IntoIterator<IntoIter=I>, I:Iterator<Item=T>, T>(s:S){let z=s.map(x=>x+x);}",
        path,
    )
    .unwrap_err();
    assert!(error.contains("T: Add<T>"), "{error}");
    transpile("fn ok<T:Add<T,Output=T>+PartialEq>(x:T)->T{return [x].map(y=>y+x).filter(y=>y==x).fold(x,(a,b)=>a+b);} wt ok(3);",path).unwrap();
}

#[test]
fn sequence_algorithms_require_only_their_declared_capabilities() {
    let path = Path::new("sequence_bounds.rusk");
    for (code, expected) in [
        (
            "fn f<S:SequenceMut<T>,T>(ref s:S){s.sort_by_key(x=>x);}",
            "T: Ord",
        ),
        (
            "fn f<S:SequenceMut<T>,T>(ref s:S){s.sort_by_comp((x,y)=>x<y);}",
            "T: PartialOrd",
        ),
        (
            "fn f<S:Sequence<Item=Int>>(ref s:S){s.sort();}",
            "S: SequenceMut<Int>",
        ),
        ("let a=PersistentArray([2]); a.rotate(1);", "SequenceMut"),
        (
            "fn f<S:IntoIterator>(s:S){let it=s.map(x=>x+x);}",
            "S::IntoIter::Item: Add",
        ),
    ] {
        let error = transpile(code, path).unwrap_err();
        assert!(error.contains(expected), "{code}: {error}");
    }
}

#[test]
fn unrelated_overloads_do_not_hide_standard_lambda_obligations() {
    let path = Path::new("overload_callback.rusk");
    for overload in [
        "fn map(s:Str,n:Int)->Int{return n;}",
        "fn map<F:Callable>(s:Str,f:F)->Int{return f(1);}",
        "fn map<T>(s:Vec<T>,n:Int)->Int{return n;}",
    ] {
        let code = format!("{overload} fn unused<T>(x:T){{let a=[x].map(y=>y+y);}}");
        let error = transpile(&code, path).unwrap_err();
        assert!(error.contains("T: Add<T>"), "{error}");
        transpile(&format!("{overload} wt [1].map(y=>y+y).collect();"), path).unwrap();
    }
}

#[test]
fn check_trait_defaults_once_even_without_a_concrete_use() {
    let path = Path::new("default_body.rusk");
    for (src, reason) in [
        (
            "trait A {fn f(self)->Int{return false;}}",
            "expects Int, got Bool",
        ),
        ("trait A {fn f(self){wt self;}}", "Self: Writable"),
        (
            "trait A {type X;fn f(self,x:Self::X){wt x;}}",
            "Self::X: Writable",
        ),
        (
            "trait A {fn f(self){wt self;}} impl A for Int{fn f(self){wt 1;}}",
            "Self: Writable",
        ),
        (
            "trait A {fn f(self){if false {wt missing;}}}",
            "undefined variable",
        ),
    ] {
        let msg = transpile(src, path).unwrap_err();
        assert!(
            msg.starts_with("default_body.rusk:1:") && msg.contains(reason),
            "{src}: {msg}"
        );
    }
    for src in [
        "trait A:Writable{fn f(self){wt self;}}",
        "trait A {type X:Writable;fn f(self,x:Self::X){wt x;}}",
        "trait A {fn f()->Int;fn g(self)->Int{return Self::f();}}",
        "trait A {fn get(self)->Int;} trait B:A {fn f(self)->Int{return self.get();}}",
    ] {
        transpile(src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}

#[test]
fn user_methods_are_not_checked_as_library_adapters() {
    let path = Path::new("adapter_name.rusk");
    for src in [
        "impl Vec<Int>{fn map<F:Callable>(self,f:F)->Int{return f(1,2);}} wt [2].map((x:Int,y:Int)=>x+y);",
        "impl Vec<Int>{fn filter<F:Callable>(self,f:F)->Int{return f(1,2);}} wt [2].filter((x:Int,y:Int)=>x+y);",
        "trait Do{fn fold<F:Callable>(self,x:Int,f:F)->Int;}impl Do for Vec<Int>{fn fold<F:Callable>(self,x:Int,f:F)->Int{return f(x);}}wt [2].fold(4,(x:Int)=>x);",
        "fn filter<F:Callable>(xs:Vec<Int>,f:F)->Int{return f(1,2);}wt [2].filter((x:Int,y:Int)=>x+y);",
        "let a=[2,1];sort_by_comp(a,(x:Int,y:Int)=>Int(x<y));",
    ] {
        transpile(src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}

#[test]
fn trait_signatures_and_named_defaults_are_checked_without_an_impl() {
    let path = Path::new("prototype.rusk");
    for (src, reason) in [
        (
            "trait X{fn run(self,n:Missing)->Bool;}",
            "unknown type 'Missing'",
        ),
        (
            "trait X<T>{fn run(self,n:T)->Unknown;}",
            "unknown type 'Unknown'",
        ),
        (
            "trait X{fn run(self,n:Int,n:Int);}",
            "duplicate variable 'n'",
        ),
        (
            "trait X{fn run(self,*,n:Int=false);}",
            "expects Int, got Bool",
        ),
        ("trait X<T>{fn run(self,*,n:T=1);}", "expects T, got Int"),
        (
            "trait X{fn run(self,n:Self::Missing);}",
            "no bound declares associated type",
        ),
        ("trait X<T>{fn run(self,n:T,*,p:T=n+n);}", "T: Add<T>"),
    ] {
        let message = transpile(src, path).unwrap_err();
        assert!(
            message.starts_with("prototype.rusk:1:") && message.contains(reason),
            "{src}: {message}"
        );
    }
    for src in [
        "trait X<T>{fn run(self,n:T,*,p:T=n)->T;}",
        "trait X<T:Add<T,Output=T>>{fn run(self,n:T,*,p:T=n+n)->T;}",
        "trait X{type Item;fn get(self)->Self::Item;fn f(self,*,x:Self::Item=self.get());}",
    ] {
        transpile(src, path).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
}

#[test]
fn inherited_equalities_and_trait_predicates_apply_without_an_invocation() {
    let path = Path::new("trait_predicates.rusk");
    let base =
        "trait Source{type Item;} trait Left:Source<Item=Int>{} trait Right:Source<Item=Bool>{}\n";
    for src in [
        "trait Both:Left+Source<Item=Int>{}",
        "fn f<T:Left>(x:T::Item)->Int where T:Source<Item=Int>{return x;}",
        "trait Mid:Source{} trait End:Mid<Item=Int>{} impl Source for Int{type Item=Int;}impl Mid for Int{}impl End for Int{}",
        "trait Data<X:Writable>{fn get(self)->X;}fn f<T:Data<U>,U>(x:T){wt x.get();}",
        "trait Data<X> where X:Writable {fn show(self,y:X){wt y;}}",
        "trait Data where Self:Writable {fn show(self){wt self;}}",
        "trait Data:Source where Self::Item:Writable{fn get(self)->Self::Item;fn show(self){wt self.get();}}",
        "fn f<T>(x:T)where Bool:Source{} impl Source for Bool{type Item=Int;}",
        "trait Data{type Item:Writable;}fn f<T:Data<Item=U>,U>(x:T::Item){wt x;}",
        "fn f<T:Source<Item=U>,U>(x:U)where T::Item:Writable{wt x;}",
        "trait Data{type Next:Data;}fn f<T:Data<Next=T>>(){}",
    ] {
        transpile(&format!("{base}{src}"), path).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
    for (src, reason) in [
        (
            "trait Data<X:Writable>{}struct P{}trait No:Data<P>{}",
            "unsatisfied concrete requirement 'Writable'",
        ),
        (
            "trait Data{type Item:Writable;}struct P{}fn f<T:Data<Item=P>>(){}",
            "unsatisfied concrete requirement 'Writable'",
        ),
        ("trait Data<Self>{}", "duplicate type parameter 'Self'"),
        (
            "trait X<T> where Self:X<Vec<T>>{}",
            "expansion limit exceeded",
        ),
        (
            "impl<T> Vec<T> where Int:Source{}",
            "unsatisfied concrete requirement 'Source'",
        ),
        (
            "trait Both:Left+Right{}",
            "conflicting bindings for associated type 'Item'",
        ),
        (
            "fn f<T:Source<Item=Int>>()where T:Source<Item=Bool>{}",
            "previous binding here",
        ),
        ("fn f<T:Left+Right>(){}", "conflicting bindings"),
        ("trait Bad:Source<Item=Missing>{}", "unknown type 'Missing'"),
        (
            "trait Bad{type X:Source<Missing=Bool>;}",
            "unknown associated type 'Missing'",
        ),
        (
            "trait Bad where Int:Source{}",
            "unsatisfied concrete requirement 'Source'",
        ),
        (
            "trait Data<X:Writable>{}struct R{}fn f<T:Data<R>>(){}",
            "unsatisfied concrete requirement 'Writable'",
        ),
        (
            "trait Bad{fn f(self)where Int:Source;}",
            "unsatisfied concrete requirement 'Source'",
        ),
        (
            "fn f<T>()where Int:Source{}",
            "unsatisfied concrete requirement 'Source'",
        ),
        (
            "trait Mid:Source{} trait End:Mid<Item=Int>{} impl Source for Int{type Item=Bool;}impl Mid for Int{}impl End for Int{}",
            "associated type 'Item' does not match",
        ),
    ] {
        let msg = transpile(&format!("{base}{src}"), path).unwrap_err();
        assert!(
            msg.starts_with("trait_predicates.rusk:") && msg.contains(reason),
            "{src}: {msg}"
        );
    }
}
