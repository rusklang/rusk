use super::*;

#[test]
fn checks_truth_contracts_and_indexed_updates() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        (
            "impl Truth for Int {fn truth(self)->Bool{return false;}}",
            "cannot implement a standard trait for a foreign type",
        ),
        (
            "impl Not for Int {type Output=Int; fn not(self)->Int{return 7;}}",
            "cannot implement a standard trait for a foreign type",
        ),
        (
            "wt if 0.5 { 1 } else { 2 };",
            "no truth conversion for Float",
        ),
        (
            "struct K{x:Int;} fn __bool__(x:K)->Bool{return true;} if K{x:1} {}",
            "trait requirement 'Truth' not satisfied for K",
        ),
        (
            "struct K{x:Int;} impl Truth for K{fn truth(self)->Int{return self.x;}}",
            "trait 'Truth' expects Bool, got Int",
        ),
        (
            "struct K{x:Int;} impl Truth for K{fn truth(ref self)->Bool{return true;}}",
            "incompatible declaration of 'truth' for trait 'Truth'",
        ),
        (
            "fn bad<T: Not>(x:T)->Bool{return !x;}",
            "Require T: Not<Output = Bool>",
        ),
        (
            "fn bad<T: Not>(x:T){if !x {}}",
            "requires 'T::Output: Truth'",
        ),
        ("fn bad<T>(x:T){if x {}}", "requires 'T: Truth'"),
        ("fn bad<T>(x:T){while x {}}", "requires 'T: Truth'"),
        ("fn bad<T>(x:T){wt true && x;}", "requires 'T: Truth'"),
        ("fn bad<T>(x:T){wt x || false;}", "requires 'T: Truth'"),
        ("fn bad<T>(x:T){wt !x;}", "requires 'T: Truth'"),
        ("fn bad<T>(x:T){wt !x;}", "requires 'T: Not'"),
        (
            "let d=Dict::<Int,Str>(); d[0]*=2;",
            "trait requirement 'MulAssign<Int>' not satisfied for Str at '*='",
        ),
        (
            "struct P{x:Int;} impl IndexSet<Int,Int> for P{fn index_set(ref self,ref k:Int,v:Int){self.x=v;}}",
            "incompatible declaration of 'index_set' for trait 'IndexSet'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{diagnostic}");
    }
}
#[test]
fn checks_assignment_expressions_and_mutating_hooks() {
    let path = Path::new("example.rusk");
    for (source, message) in [
        ("let x=1; wt x+=2;", "put parentheses around an assignment"),
        (
            "let x=1; let v=x=3;",
            "put parentheses around an assignment",
        ),
        (
            "fn f(n:Int){} let x=1; f(x=2);",
            "put parentheses around an assignment",
        ),
        ("wt (1+2=4);", "invalid assignment target"),
        ("let a=[1]; wt (a[0]=false);", "expected Int"),
        ("fn f(ref n:Int){} let x=1; f((x=2));", "must be a variable"),
        (
            "impl AddAssign<Int> for Int {fn add_assign(ref self,y:Int){}}",
            "cannot implement a standard trait for a foreign type",
        ),
        (
            "struct A{n:Int;} impl AddAssign<Int> for A{fn add_assign(ref self,y:Int)->Int{return y;}}",
            "trait 'AddAssign' expects Unit, got Int",
        ),
        (
            "struct A{n:Int;} impl AddAssign<Int> for A{fn add_assign(self,n:Int){}}",
            "incompatible declaration of 'add_assign' for trait 'AddAssign'",
        ),
        (
            "struct A{n:Int;} impl Assign for A {fn assign(ref self,b:Self)->Int{return 1;}} let a=A{n:0};a=a;",
            "example.rusk:1:65: trait 'Assign' expects Unit, got Int",
        ),
        (
            "struct A{n:Int;} impl Assign for A {fn assign(self,b:Self){}}",
            "incompatible declaration of 'assign' for trait 'Assign'",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{source}\n{diagnostic}");
    }
}
#[test]
fn validates_arithmetic_hooks_for_record_values() {
    let path = Path::new("operator.rusk");
    for (source, message) in [
        (
            "struct A{} impl Add<A> for A{type Output=Int;fn add(self,rhs:A){}}",
            "trait 'Add' expects Int, got Unit",
        ),
        (
            "struct A{} impl Sub<Int> for A{type Output=Int;fn sub(ref self,b:Int)->Int{return b;}}",
            "incompatible declaration of 'sub' for trait 'Sub'",
        ),
        (
            "struct A{} impl Add<A> for A{type Output=Int;fn add(ref self,ref b:A)->Int{return 1;}}",
            "incompatible declaration of 'add' for trait 'Add'",
        ),
        (
            "struct A{} fn __add__(a:A,b:A)->A{return a;} let x=A(); wt x+x;",
            "trait requirement 'Add<A>' not satisfied for A",
        ),
    ] {
        let diagnostic = transpile(source, path).unwrap_err();
        assert!(diagnostic.contains(message), "{diagnostic}");
    }
}
#[test]
fn checks_total_order_and_output_hooks() {
    for (source, message) in [
        ("wt (1.0,2) <=> (2.0,1);", "trait requirement 'Ord'"),
        (
            "let xs:Vec<Float>=[];sort(xs);",
            "order.rusk:1:22: trait requirement 'Ord' not satisfied for 'sort'",
        ),
        ("wt 1 <=> 2 <=> 3;", "syntax error"),
        ("wt Some(1.0) <=> Some(2.0);", "trait requirement 'Ord'"),
        (
            "enum E { A } fn __lt__(a:E,b:E)->Bool {return true;} wt E::A < E::A;",
            "trait requirement 'PartialOrd'",
        ),
        (
            "enum E { A } fn __cmp__(a:E,b:E)->Ordering {return Ordering::Equal;} wt E::A <=> E::A;",
            "trait requirement 'Ord'",
        ),
        (
            "#[derive(Eq)] struct A {} impl PartialOrd for A {fn partial_cmp(self,b:Self)->Option<Ordering>{return None;}} wt A() <=> A();",
            "trait requirement 'Ord'",
        ),
        (
            "#[derive(Eq)] struct A {} impl PartialOrd for A {fn partial_cmp(self,b:Self)->Option<Ordering>{return None;}} impl Ord for A {fn cmp(self,b:Self)->Int{return 0;}}",
            "trait 'Ord' expects Ordering, got Int",
        ),
        (
            "#[derive(PartialEq)] struct A {} impl PartialOrd for A {fn partial_cmp(ref self,b:Self)->Option<Ordering>{return None;}}",
            "incompatible declaration of 'partial_cmp'",
        ),
        ("wt 1 <=> true;", "requires operands of the same type"),
        (
            "enum E { A } impl Writable for E {fn write(self)->Int{return 0;}} wt E::A;",
            "trait 'Writable' expects Unit, got Int",
        ),
        (
            "enum E { A } impl WritableMut for E {fn write_mut(ref self){}} wt E::A;",
            "requires a variable",
        ),
        (
            "{ enum Ordering { Less, Equal, Greater } wt Ordering::Less < Ordering::Greater; }",
            "trait requirement 'PartialOrd'",
        ),
    ] {
        let error = transpile(source, Path::new("order.rusk")).unwrap_err();
        assert!(error.contains(message), "{source}: {error}");
    }
}

#[test]
fn overflow_functions_require_matching_integers() {
    let path = Path::new("overflow.rusk");
    for source in [
        "let x = 1; let y = 2i128; wt x.wrapping_add(y);",
        "let x = 1i128; let y = 2; let z = checked_mul(x, y);",
        "wt overflowing_sub(true, false);",
        "wt saturating_mul(1.5, 2.0);",
        "wt __overflowing_add__(1, 2);",
    ] {
        let error = transpile(source, path).unwrap_err();
        assert!(
            error.contains("no matching overload") || error.contains("undefined function"),
            "{source}: {error}"
        );
    }
}

#[test]
fn output_requires_explicit_implementations_and_checks_nested_values() {
    for (source, why) in [
        (
            "struct Row{} wt (1,[(true,Row())]);",
            "no output writer for Row at item[1][][1]",
        ),
        ("fn bad<T>(x:T){wt x;}", "requires 'T: Writable'"),
        (
            "fn bad<T:WritableMut>(x:T){wt [x];}",
            "requires 'Vec<T>: Writable'",
        ),
        ("fn bad<T>(x:T){wr (x,1);}", "requires '(T, Int): Writable'"),
        (
            "struct Row{} fn __write__(x:Row){wr 1;} wt Row();",
            "no output writer for Row",
        ),
        (
            "struct Row{} impl Writable for Row{fn write(ref self){}}",
            "incompatible declaration of 'write'",
        ),
        (
            "struct Row{} impl Writable for Row{fn write(self){}} wt [Row(),Row()]; wt Some(Row());",
            "no output writer for Option<Row>",
        ),
    ] {
        let message = transpile(source, Path::new("output.rusk")).unwrap_err();
        assert!(message.contains(why), "{source}: {message}");
    }
}
