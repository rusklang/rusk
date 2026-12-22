use super::*;

#[test]
fn binary_operator_bounds_include_the_rhs_and_update_kind() {
    let path = Path::new("bits.rusk");
    for (source, reason) in [
        (
            "fn unused<T: Shl<Int>>(x:T){ wt x << true; }",
            "operator '<<' requires 'T: Shl<Bool>'",
        ),
        (
            "fn unused<T: Shl<Int>,U>(x:T,y:U){ wt x << y; }",
            "operator '<<' requires 'T: Shl<U>'",
        ),
        (
            "fn unused<T: Shl<Int>>(x:T){ wt (x << 1) >> 2; }",
            "operator '>>' requires 'T::Output: Shr<Int>'",
        ),
        (
            "fn unused<T: Shl<Int>>(x:Vec<T>){ x[0] <<= 1; }",
            "operator '<<=' requires 'T: ShlAssign<Int>'",
        ),
        (
            "fn unused<T: BitAndAssign<T>>(x:T,y:T){ wt x & y; }",
            "operator '&' requires 'T: BitAnd<T>'",
        ),
        (
            "struct Word{x:Int;} fn __shl__(a:Word,b:Int)->Int{return 0;} let x=Word{x:1}; wt x << 1;",
            "trait requirement 'Shl<Int>' not satisfied for Word",
        ),
        (
            "struct Word{x:Int;} fn __ishl__(ref a:Word,b:Int){} let x=Word{x:1}; x <<= 1;",
            "trait requirement 'ShlAssign<Int>' not satisfied for Word",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(
            message.contains("bits.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
}

#[test]
fn power_and_remainder_check_projected_outputs_before_specialization() {
    for (source, reason) in [
        ("fn unused<T: Pow<Int>,U>(x:T,n:U){wt x**n;}", "T: Pow<U>"),
        (
            "fn unused<T: Pow<Int>>(x:T,n:Int){wt (x**n)%n;}",
            "T::Output: Rem<Int>",
        ),
        ("fn unused<T: Rem<T>>(x:T,y:T){x%=y;}", "T: RemAssign<T>"),
        ("fn unused<T: Pow<Int>>(x:T){x**=1;}", "T: PowAssign<Int>"),
    ] {
        let message = transpile(source, Path::new("pow.rusk")).unwrap_err();
        assert!(
            message.contains("pow.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
}

#[test]
fn multiply_and_divide_distinguish_binary_and_compound_contracts() {
    for (source, reason) in [
        ("fn unused<T: Mul<Int>>(x:T){x*=1;}", "T: MulAssign<Int>"),
        ("fn unused<T: DivAssign<Int>>(x:T){wt x/1;}", "T: Div<Int>"),
        (
            "fn unused<T: Mul<U>,U>(x:T,y:U){wt (x*y)/y;}",
            "T::Output: Div<U>",
        ),
        ("fn unused<T: Mul<Int>>(x:T){x/=2;}", "T: DivAssign<Int>"),
    ] {
        let msg = transpile(source, Path::new("mul.rusk")).unwrap_err();
        assert!(msg.contains("mul.rusk:1:") && msg.contains(reason), "{msg}");
    }
}

#[test]
fn associated_outputs_must_match_their_destination_before_specialization() {
    let path = Path::new("outputs.rusk");
    for body in [
        "return x+x;",
        "let y:T=x+x; return y;",
        "let y=x+x; return y;",
        "x=x+x; return x;",
        "let xs=[x]; xs[0]=x+x; return xs[0];",
        "return if true {x} else {x+x};",
        "return if true {x+x} else {x};",
        "let xs=[x,x+x]; return xs[0];",
        "let xs=[x+x,x]; return xs[1];",
    ] {
        let source = format!("fn double<T:Add<T>>(x:T)->T{{{body}}}");
        let message = transpile(&source, path).unwrap_err();
        assert!(
            message.contains("outputs.rusk:1:")
                && message.contains("T::Output")
                && message.contains("T: Add<T, Output = T>"),
            "{source}: {message}"
        );
        transpile(&source.replace("Add<T>", "Add<T,Output=T>"), path).unwrap();
    }
    for (source, reason) in [
        (
            "fn bad<T:Add<T>>(x:T)->T::Output{return x;}",
            "expects T::Output, got T",
        ),
        (
            "fn bad<T:Add<T,Output=Int>>(x:T)->T{return x+x;}",
            "expects T, got Int",
        ),
        (
            "fn bad<T:Neg>(x:T)->Vec<T>{return [-x];}",
            "expects Vec<T>, got Vec<T::Output>",
        ),
        (
            "fn bad<T:Neg>(x:T)->(T,T){return (x,-x);}",
            "expects (T, T), got (T, T::Output)",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(message.contains(reason), "{source}: {message}");
    }
    transpile("fn good<T:Add<U,Output=Int>,U>(x:T,y:U)->Int{return x+y;} fn same<T:Neg>(x:T)->T::Output{return -x;}",path).unwrap();
}

#[test]
fn projected_int128_context_accepts_literals_but_not_int_bindings() {
    let path = Path::new("wide.rusk");
    transpile(
        "fn wide<T: Add<T, Output=Int128>>(x:T)->T::Output{return 1;} wt wide(3i128);",
        path,
    )
    .unwrap();
    transpile("fn pair<T: Add<T, Output=Int128>>(x:T)->(T::Output,Vec<T::Output>){return (1,[2,3]);} wt pair(3i128)[0];",path).unwrap();
    transpile("fn choose<T: Add<T, Output=Int128>>(x:T)->T::Output{return if true {1} else {2};} wt choose(3i128);",path).unwrap();
    transpile(
        "fn both<T: Add<T, Output=Int>>(x:T)->Bool{return true && (x+x);} wt both(1);",
        path,
    )
    .unwrap();
    let e = transpile(
        "fn wrong<T: Add<T, Output=Int128>>(x:T)->T::Output{let n=1;return n;}",
        path,
    )
    .unwrap_err();
    assert!(e.contains("expects Int128, got Int"), "{e}");
}

#[test]
fn extrema_use_order_only_for_equal_operand_types() {
    let path = Path::new("extrema.rusk");
    let message = transpile("fn missing<T>(x:T,y:T)->T{return x <? y;}", path).unwrap_err();
    assert!(
        message.contains("T: Min<T>") && message.contains("T: PartialOrd"),
        "{message}"
    );
    for (source, reason) in [
        (
            "fn bad<T:PartialOrd>(x:T,y:Bool){x >?= y;}",
            "T: MaxAssign<Bool>",
        ),
        ("fn bad<T:Min<T>>(x:T,y:T){x <?= y;}", "T: MinAssign<T>"),
        (
            "fn bad<T:Max<T>>(x:T,y:T)->T{return x >? y;}",
            "T: Max<T, Output = T>",
        ),
        (
            "struct X{n:Int;} fn __max__(a:X,b:X)->X{return a;} let x=X{n:1}; let y=x >? x;",
            "trait requirement 'Max<X>'",
        ),
    ] {
        let message = transpile(source, path).unwrap_err();
        assert!(
            message.contains("extrema.rusk:1:") && message.contains(reason),
            "{message}"
        );
    }
    transpile(
        "fn both<T:Ord>(x:T,y:T)->T{x <?= y; x >?= y; return (x <? y) >? x;}",
        path,
    )
    .unwrap();
}
