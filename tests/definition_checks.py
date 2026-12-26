"""Definition-time resolution on unused, called, and non-generic functions."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess
import sys


# Case numbers refer to the post-0.3.0 name-resolution audit.
PRELUDE = """enum Color { Red, Green }
enum Choice<U> { Value(U) }
struct P { n: Int; }
"""

FORWARD = {
    10: "type A=B; type B=Int; let n:A=1; wt n;",
    11: "struct S { y:A; } type A=Int; let a=S{y:1}; wt a.y;",
    12: "let n:A=1; type A=Int; wt n;",
    13: "fn id(a:A)->A{return a;} type A=Int; wt id(1);",
}
INVALID = {
    # Bad statement, correction, diagnostic fragment.
    23: ("let a=Color::@Blue;", "let a=Color::Red;", "Color::Blue"),
    24: ("let a=Choice::@Bad(x);", "let a=Choice::Value(x);", "Choice::Bad"),
    25: ("let a=Choice::@Value(x,x);", "let a=Choice::Value(x);", "variant arguments"),
    26: ("let a=Color::@Red(x);", "let a=Color::Red;", "variant arguments"),
    27: ("let a=Color::@missing();", "let a=Color::Green;", "Color::missing"),
    28: ("let a=T::@MISSING;", "let a=x;", "MISSING"),
    29: ("let a=Int::@MISSING;", "let a=1;", "MISSING"),
    36: ("let a=Choice::Value(x);match a {Choice::@Unknown(y)=>{}}",
         "let a=Choice::Value(x);match a {Choice::Value(y)=>{}}", "Choice::Unknown"),
    51: ("let a=x;let @a=x;", "let a=x;let b=a;", "duplicate variable 'a'"),
    54: ("let a=Some(x);let z=@match a {Some(y)=>y,};",
         "let a=Some(x);let z=match a {Some(y)=>y,None=>x,};", "missing: None"),
}
BOUNDS = {
    33: ("let a=Choice::Value(x);let b=match a {Choice::Value(y)=>y,};wt @b;", "Writable"),
    34: ("let a=Choice::Value(x);match a {Choice::Value(y)=>{wt @y;}}", "Writable"),
    35: ("let a=Choice::Value(x);match a {Choice::Value(y)=>{let b=y@+y;}}", "Add<T>"),
    39: ("struct Local{v:T;}let b=Local{v:x};wt b.@v;", "Writable"),
    40: ("type A=T;let a:A=x;wt @a;", "Writable"),
    48: ("let a:Choice<T>=Choice::Value(x);match a {Choice::Value(y)=>{wt @y;}}", "Writable"),
    49: ("let a:Choice<T>=Choice::Value(x);match a {Choice::Value(y)=>{let b=y@+y;}}", "Add<T>"),
}


def cases():
    for use, call in [("unused", ""), ("int", "f(1,true);"), ("record", "f(P{n:2},true);")]:
        for number, (bad, good, reason) in INVALID.items():
            for body, diagnostic in [(bad, reason), (good, None)]:
                yield marked(number, use, f"fn f<T>(x:T,flag:Bool){{\n{body}\n}}{call}", diagnostic)
        for number, (body, bound) in BOUNDS.items():
            for constraint, diagnostic in [("", bound), (":" + bound, None)]:
                if not diagnostic and use == "record":
                    continue
                yield marked(number, use, f"fn f<T{constraint}>(x:T,flag:Bool){{\n{body}\n}}{call}", diagnostic)
        if use != "record":
            for number, body in FORWARD.items():
                yield number, use, f"fn f<T:Writable>(x:T,flag:Bool){{\n{body}\n}}{call}", None
    for number, (bad, good, reason) in INVALID.items():
        for body, diagnostic in [(bad, reason), (good, None)]:
            source = "fn f(x:Int,flag:Bool){\n" + body.replace("T::", "Int::") + "\n}"
            yield marked(number, "ordinary", source, diagnostic)


# @ marks the required primary position. Keep cases() unchanged as input
# to the published compiler and add new probes in the functions below.
def marked(name, use, source, reason=None, note=None):
    if not reason:
        return name, use, source.replace("@", ""), None
    before, after = source.split("@")
    lines = (PRELUDE + before).split("\n")
    prefix = f"main.rusk:{len(lines)}:{len(lines[-1])+1}: "
    return name, use, before + after, (prefix, reason, note)


def propagation():
    paths = [
        ("alias", "type A=B;type B=T;let a:A=x;wt @a;", "Writable", "Writable"),
        ("field", "struct S{a:A;}type A=T;let r=S{a:x};wt r.@a;", "Writable", "Writable"),
        ("capture", "let g=()=>{return x;};wt @g();", "Writable", "Writable"),
        ("local", "fn g(y:T)->T{return y;}wt @g(x);", "Writable", "Writable"),
        ("tuple", "let (y,z)=(x,true);let a=y@+y;", "Add<T>", "Add<T>"),
        ("vector", "let a=[x];let y=a[0];let z=y@+x;", "Add<T>", "Add<T>"),
        ("match", "match Choice::Value(x){Choice::Value(y)=>{let a=y@+x;}}",
         "Add<T>", "Add<T>"),
        ("chain", "let n=[x].map(y=>y).filter(y=>true).fold(x,(a,b)=>a@+b);",
         "Add<T, Output=T>", "Add<T>"),
        ("dead", "if false {wt @x;}", "Writable", "Writable"),
        ("guard", "match true{_ if false=>{wt @x;},_=>{}}", "Writable", "Writable"),
        ("loop", "outer: loop{loop{break outer;}wt @x;}", "Writable", "Writable"),
    ]
    for name, body, required, reason in paths:
        ordinary = "fn f(x:Int){type T=Int;\n" + body + "\n}f(3);"
        yield marked(name, "ordinary", ordinary)
        for use, call in [("unused", ""), ("int", "f(3);")]:
            for bound in ["", ":PartialEq", ":" + required]:
                src = f"fn f<T{bound}>(x:T){{\n{body}\n}}{call}"
                yield marked(name, use + bound, src, None if bound == ":" + required else reason)


def deferred():
    # Each body is valid on its own. The arity, input, output or ref
    # restriction is only observable once f is known.
    for name, body, good, bad, reason in [
        ("arity", "wt @f(1);", "(a:Int)=>a", "()=>1", "lambda expects"),
        ("input", "wt f(@1);", "(a:Int)=>a", "(a:Bool)=>a", "expects Bool, got Int"),
        ("output", "let n:Int=@f(1);", "(a:Int)=>a", "(a:Int)=>true", "expected Int, got Bool"),
        ("ref", "wt f(@1);", "(a:Int)=>a", "(ref a:Int)=>a", "argument 1 of 'f' must be a variable for a 'ref' parameter"),
        ("index", "let a=f(1);wt a@[0];", "(a:Int)=>[a]", "(a:Int)=>a", "Index"),
        ("field", "let a=f(1);a.@n+=1;", "(a:Int)=>P{n:a}", "(a:Int)=>a",
         "has no field 'n'"),
        ("tuple assignment", "let a=f(1);a[0]=@false;", "(a:Int)=>(true,a)", "(a:Int)=>(a,true)",
         "tuple assignment expects Int, got Bool"),
        ("tuple arity", "let a=f(1);a[@2]=1;", "(a:Int)=>(a,a,a)", "(a:Int)=>(a,a)",
         "tuple index out of range"),
        ("width", "let a=f(1);a+=@9223372036854775809;", "(a:Int)=>Int128(a)", "(a:Int)=>a",
         "integer literal out of range for Int"),
        ("empty vector depth", "let a=f(1);@a=[[]];", "(a:Int)=>[[true]]", "(a:Int)=>[true]",
         "expected Vec<Bool>, got Vec<Vec<Int>>"),
        ("literal length", "let a=f(1);a=@[1;2];", "(a:Int)=>StaticArray::<Int,2>(a)",
         "(a:Int)=>StaticArray::<Int,3>(a)", "expected 3 array elements, got 2"),
        ("array element", "let a=f(1);a[0]=@[true];", "(a:Int)=>[Array([true])]",
         "(a:Int)=>[Array([a])]", "array literal expects Vec<Int>, got Vec<Bool>"),
        ("push element", "let a=f(1);a[0].push_back(@false);", "(a:Int)=>[[true]]", "(a:Int)=>[[a]]",
         "push_back expects Int, got Bool"),
        ("any", "wt [1].@any(f);", "(a:Int)=>true", "(a:Int)=>a", "expected Bool, got Int"),
        ("fold", "wt [1].@fold(0,f);", "(a:Int,b:Int)=>a+b", "(a:Int,b:Int)=>true",
         "expected Int, got Bool"),
    ]:
        src = "fn invoke<F:Callable>(f:F){\n" + body + "\n}\n"
        yield marked(name, "unused callback", src)
        yield marked(name, "valid callback", src + f"invoke({good});")
        yield marked(name, "invalid callback", src + f"invoke({bad});",
                     reason, "main.rusk:7:1: while instantiating 'invoke'")


def delayed_bounds():
    # Only the operand comes from a callback. A concrete call must never
    # supply a bound missing from the declaration of the receiver.
    for name, body, required, reason, value in [
        ("value", "x@[0]=g();", "IndexSet<Int,Int>", "T: IndexSet<", "[0]"),
        ("key", "x@[g()]=1;", "IndexSet<Int,Int>", "T: IndexSet<", "[0]"),
        ("read", "let a=x@[g()];", "Index<Int,Int>", "T: Index<", "[0]"),
        ("method", "x.@index(g());", "Index<Int,Int>", "require T: Index", "[0]"),
        ("add", "x.@add(g());", "Add<Int,Output=Int>", "require T: Add", "1"),
        ("update", "x@[g()]+=1;", "Index<Int,Int>+IndexSet<Int,Int>", "T: Index<", "[0]"),
    ]:
        def source(bound):
            return f"fn run<T{bound},F:Callable>(x:T,g:F){{\n{body}\n}}\n"

        for bound in ["", ":" + required]:
            for use, call in [("unused", ""), ("called", f"run({value},()=>0);")]:
                yield marked(name, use + bound, source(bound) + call, None if bound else reason)
        src = source(":" + required).replace("@", "").replace("g()", "@g()")
        yield marked(name, "wrong operand", src + f"run({value},()=>true);",
                     "expected Int, got Bool", "main.rusk:7:1: while instantiating 'run'")

    # P also implements Index<Str,Int>. The definition of read_key does
    # not allow that implementation, even once the caller supplies P.
    src = """impl Index<Int,Int> for P{fn index(self,key:Int)->Int{return self.n;}}
impl Index<Bool,Int> for P{fn index(self,key:Bool)->Int{return self.n;}}
impl Index<Str,Int> for P{fn index(self,key:Str)->Int{return self.n;}}
fn read_key<T:Index<Int,Int>+Index<Bool,Int>,F:Callable>(x:T,g:F){
wt x@[g()];
}
"""
    for key in ["1", "true", '"s"']:
        call = f"read_key(P{{n:0}},()=>{key});"
        yield marked("overloaded index", key, src + call,
                     "no declared bound of 'index'" if key == '"s"' else None,
                     "main.rusk:10:1: while instantiating 'read_key'")


def transpile(binary, target, source):
    with TemporaryDirectory() as folder:
        path = Path(folder) / "definition check.rusk"
        path.write_text(PRELUDE + source)
        result = subprocess.run([binary, "transpile", path, "--target", target, "-o", "/dev/null"],
                                text=True, capture_output=True, timeout=30)
        return result.returncode, result.stderr.replace(str(path), "main.rusk")


def check(case):
    target, (number, use, source, diagnostic) = case
    code, error = transpile(sys.argv[1], target, source)
    if diagnostic is None:
        ok = code == 0 and not error
    else:
        prefix, reason, note = diagnostic
        ok = (code == 1 and error.startswith(prefix) and reason in error.splitlines()[0]
              and (note is None or note in error.splitlines()[1:]))
    if not ok:
        return f"{target} #{number} {use} expected {diagnostic!r}, got {code}: {error}\n{source}"


if __name__ == "__main__":
    inputs = [*cases(), *propagation(), *deferred(), *delayed_bounds()]
    matrix = [(target, item) for item in inputs for target in ("llvm-ir", "cpp")]
    with ThreadPoolExecutor(max_workers=4) as pool:
        failures = list(filter(None, pool.map(check, matrix)))
    print(f"{len(matrix)} definition checks, {len(failures)} failures")
    if failures:
        sys.exit("\n".join(failures))
