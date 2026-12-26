"""Count direct allocation calls in generated Linux x86-64 object files."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

# GNU ld --wrap redirects references from our object files. libc's internal
# allocations, such as buffering stdout, are outside the generated program.
COUNTER = r"""
#include <stddef.h>
#include <stdio.h>
static size_t calls;
void *__real_malloc(size_t);
void *__real_calloc(size_t, size_t);
void *__real_realloc(void *, size_t);
void *__real__Znwm(size_t);
void *__real__Znam(size_t);
void *__wrap_malloc(size_t n) { ++calls; return __real_malloc(n); }
void *__wrap_calloc(size_t n, size_t size) { ++calls; return __real_calloc(n, size); }
void *__wrap_realloc(void *p, size_t n) { ++calls; return __real_realloc(p, n); }
void *__wrap__Znwm(size_t n) { ++calls; return __real__Znwm(n); }
void *__wrap__Znam(size_t n) { ++calls; return __real__Znam(n); }
__attribute__((destructor)) static void report(void) { fprintf(stderr, "%zu\n", calls); }
"""
SYMBOLS = ("malloc", "calloc", "realloc", "_Znwm", "_Znam")

# Keep the loop count unknown until runtime. In the control branch the same
# values are stored in a vector, so a disconnected counter cannot report a pass.
SOURCE = """enum Flag { On, Off }
struct Pair { a: ModInt998244353; b: ModInt998244353; }
enum Item { Data(Pair), Empty }
fn read_pair(values: Vec<Pair>, i: Int) -> Pair { return values[i]; }
fn add_step(a: Int, b: Int) -> Int { return a + b; }
fn sum_direct(xs: Vec<Int>) -> Int {
    let acc = 0;
    for x in xs { acc += x; }
    return acc;
}
in mode, n: Int;
let total = 0;
if mode == 0 {
    for i in 0 .. n { total += i * 2 + 1; }
} else if mode == 1 {
    let i = 0;
    while i < n { if i >= 0 && i < n { total += 1; } i += 1; }
} else if mode == 2 {
    let flag = Flag::On;
    let i = 0;
    while i < n { if let Flag::On = flag { total += 1; } i += 1; }
} else if mode == 3 {
    let i = 0;
    while i < n { let value = i + 1; let alias = value; if alias > 0 { total += 1; } i += 1; }
} else if mode == 4 {
    let i = 0;
    while i < n { let value = 'a'; let alias = value; if alias == 'a' { total += 1; } i += 1; }
} else if mode == 5 {
    for i in 0 .. n {
        let pair = Pair { a: ModInt998244353(i), b: ModInt998244353(i+1) };
        let item = Item::Data(pair);
        let opt = Some((i, pair));
        let (k, saved) = opt?!;
        total += match item {
            Data(x) => x.a.value() + saved.b.value(),
            Empty => k,
        };
    }
} else if mode == 6 {
    let f = (i: Int) => i * 2 + n;
    for i in 0 .. n { total += f(i) - n + 1; }
} else if mode == 7 {
    let values = [0; n];
    for i in 0 .. n { values[i] = i * 2 + 1; }
    for value in values { total += value; }
} else if mode == 8 {
    let zero = ModInt998244353(0);
    let values = [Pair { a: zero, b: zero }; n];
    for i in 0 .. n {
        values[i] = Pair { a: ModInt998244353(i), b: ModInt998244353(i+1) };
    }
    for i in 0 .. n {
        let pair = read_pair(values, i);
        total += pair.a.value() + pair.b.value();
    }
} else if mode == 11 {
    let trees = [RSumQ([0; 4096], 0)];
    for i in 0 .. n { trees[0][i % 4096] += 1; }
    total = trees[0].all_prod();
} else if mode == 12 || mode == 13 {
    let xs = [3; n];
    if mode == 12 {
        total = sum_direct(xs);
    } else {
        total = fold(xs, 0, add_step);
    }
} else {
    let keys = Set::<Int>();
    for i in 0 .. n { keys.insert(i); }
    if mode == 10 {
        for i in 0 .. n {
            assert(keys.contains(i) && keys.erase(i) && keys.insert(i) && !keys.insert(i));
        }
    }
    total = keys.len();
}
wt total;
"""


def check(rusk, work):
    clang = os.environ.get("CLANG") or "clang"
    cxx = os.environ.get("CXX") or "c++"

    def run(*args):
        subprocess.run(args, cwd=work, check=True, timeout=120)

    (work / "count.c").write_text(COUNTER)
    (work / "main.rusk").write_text(SOURCE)
    run(clang, "-c", "count.c", "-o", "count.o")
    wrap = [f"-Wl,--wrap={name}" for name in SYMBOLS]
    for backend, source, compiler in [
        ("llvm-ir", "main.ll", [clang, "-Wno-override-module"]),
        ("cpp", "main.cpp", [cxx, "-std=c++20", "-pedantic-errors"]),
    ]:
        run(rusk, "transpile", "main.rusk", "--target", backend, "-o", source)
        for opt in ("-O0", "-O2"):
            run(*compiler, opt, "-c", source, "-o", "main.o")
            run(cxx, "main.o", "count.o", *wrap, "-lm", "-o", "probe")
            counts = []
            for mode, n in enumerate((10000, 1000, 1000, 1000, 1000, 10000, 10000, 10000, 10000, 4096, 4096)):
                out = subprocess.run([work / "probe"], input=f"{mode} {n}\n", cwd=work,
                                     capture_output=True, text=True, timeout=10, check=True)
                expected = n * n if mode in (0, 5, 6, 7, 8) else n
                if out.stdout != f"{expected}\n":
                    raise RuntimeError(f"{backend} {opt} {mode}: wrong sum {out.stdout!r}")
                counts.append(int(out.stderr))
            scalars, vectors, sets = counts[:7], counts[7:9], counts[9:]
            if any(scalars) or vectors[0] < 1 or vectors[0] != vectors[1]:
                raise RuntimeError(f"{backend} {opt}: unexpected scalar/vector counts {counts}")
            if sets[0] < 1 or sets[0] != sets[1]:
                raise RuntimeError(f"{backend} {opt}: Set allocated during lookups and updates: {sets}")
            nested = []
            for updates in (0, 1000):
                out = subprocess.run([work / "probe"], input=f"11 {updates}\n", cwd=work,
                                     capture_output=True, text=True, timeout=10, check=True)
                if out.stdout != f"{updates}\n":
                    raise RuntimeError(f"{backend} {opt}: incorrect nested sum {out.stdout!r}")
                nested.append(int(out.stderr))
            if nested[0] != nested[1]:
                raise RuntimeError(f"{backend} {opt}: nested updates allocated: {nested}")
            # A generic loop over a vector should use the same traversal as
            # a concrete loop. An intermediate cursor can copy the entire vector.
            traversal = []
            for mode in (12, 13):
                out = subprocess.run([work / "probe"], input=f"{mode} 10000\n", cwd=work,
                                     capture_output=True, text=True, timeout=10, check=True)
                if out.stdout != "30000\n":
                    raise RuntimeError(f"{backend} {opt}: incorrect traversal sum {out.stdout!r}")
                traversal.append(int(out.stderr))
            if traversal[0] < 1 or traversal[1] > traversal[0]:
                raise RuntimeError(f"{backend} {opt}: extra generic traversal allocations: {traversal}")
            print(f"{backend} {opt}: {scalars} scalar/aggregate allocations, {vectors} vector allocations, "
                  f"{traversal} direct/generic traversal allocations, "
                  f"{sets} Set and {nested} nested tree allocations before/after updates")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rusk", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rusk-allocations-") as directory:
        check(args.rusk.resolve(), Path(directory))
