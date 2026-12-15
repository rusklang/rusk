"""Exercise the packaged 0.1 C++ resource loader from a standalone project."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def verify(rusk, project):
    source = project / "main.rusk"
    target = project / "result.cpp"
    legacy = [rusk, "--compat=0.1"]

    # Inspect extern metadata without opening the intentionally absent C++ body.
    source.write_text(
        '/// A tuple representation.\nextern type (Int, Str){cpp_name:"Unused",}\n'
        '/// Native type.\nextern type<T> Box{cpp_name:"{T}",}\n'
        '/// Native symbol.\nextern symbol Native{code_file:"missing.hpp",}\n'
        '/// Distinct description.\nextern fn len<T>(readonly noescape data:Box<T>)->Int{code:"unused",}'
    )
    def inspect(*args):
        output = subprocess.check_output([*legacy, *args, "--file", source, "--json"],
                                         cwd=project, timeout=60)
        return json.loads(output)["entries"]

    entries = {entry["name"]: entry for entry in inspect("doc")}
    assert entries["Tuple"]["description"] == "A tuple representation."
    assert entries["Box"]["description"] == "Native type."
    assert entries["Native"]["description"] == "Native symbol."
    assert entries["Native"]["kind"] == "extern symbol"
    assert inspect("search", "distinct description") == [entries["len"]]
    param = entries["len"]["parameters"][0]
    assert param["access"] == "readonly" and param["escape"] == "noescape"
    assert not target.exists()

    def compile_source(program, error=None):
        source.write_text(program)
        target.write_bytes(b"preserved")
        result = subprocess.run([*legacy, "compile", source, "-o", target],
                                cwd=project, capture_output=True, timeout=60)
        assert not result.stdout, result
        if error is not None:
            assert result.returncode == 1 and error in result.stderr, result
            assert b".rusk:1:" in result.stderr and target.read_bytes() == b"preserved", result
        else:
            assert not result.returncode and not result.stderr, result
            return target.read_bytes()

    for name, diagnostic in [("Tuple", b"reserved tuple type constructor"),
                             ("__RuskGenerated", b"reserved internal type name")]:
        for declaration in [name, "<T> " + name, name + "<Int>"]:
            compile_source(f'extern type {declaration}{{cpp_name:"int",}}', diagnostic)

    compile_source("{struct Item{value:Int;}fn __add__(a:Item,b:Item)->Item{return a;}wt 1+2;}",
                   b"no matching function")

    left, right = project / "left.hpp", project / "right.hpp"
    left.write_bytes(b"// LEFT")
    right.write_bytes(b"RIGHT\n")
    code = compile_source('extern symbol Data{code_files:"left.hpp;right.hpp;left.hpp",}')
    assert code.count(b"// LEFTRIGHT\n// LEFT") == 1
    paths = subprocess.check_output([*legacy, "dependencies", source], cwd=project, timeout=60)
    assert sorted(paths.splitlines()) == sorted(map(os.fsencode, [source, left, right]))
    for count in [4096, 4097]:
        listing = ";".join(["left.hpp"] * count)
        code = compile_source('extern symbol Data{code_files:"' + listing + '",}',
                              b"resource limit exceeded" if count > 4096 else None)
        if code is not None:
            assert code.count(b"// LEFT") == count
    for props, message in [
        ('code_files:""', b"invalid native code_files"),
        ('code_files:"left.hpp;"', b"invalid native code_files"),
        ('code_file:"left.hpp",code_files:"right.hpp"', b"cannot specify both"),
        ('code:"code",code_files:"left.hpp"', b"cannot combine code"),
        ('code:"code",optional:"true"', b"require the embedded standard library"),
    ]:
        compile_source("extern symbol Bad{" + props + ",}", message)

    def symbol(name, deps=None):
        field = '' if deps is None else f'depends:"{deps}",'
        return f'extern symbol {name}{{code:"inline int sym_{name};",{field}}}'

    # Check each embedded dependency in isolation before checking that all
    # headers can coexist in a single C++20 submission.
    core = ("read_token", "rusk_parse_float", "RuskI128")
    runtime = {
        "__runtime_base__": ("RuskOutputBuffer", "rusk_finish_return"),
        "__runtime_token_io__": ("read_token",),
        "__runtime_float__": ("rusk_parse_float",),
        "__runtime_numeric_ops__": ("rusk_shift",),
        "__runtime_int128__": ("RuskI128",),
        "__runtime_basic_collections__": ("RuskVec",),
        "__runtime_enums__": ("rusk_enum_index",),
        "__runtime_hash_collections__": ("rusk_mix_hash",),
        "__core__": core,
        "__runtime_collections__": (*core, "RuskVec", "rusk_enum_index", "rusk_mix_hash"),
        "__runtime_lazy_iterators__": ("RuskLazyIterator",),
        "__runtime_iter_adapters__": ("RuskEnumerated",),
        "__runtime_stepped_range__": ("RuskSteppedRange",),
        "__runtime_aggregation__": ("rusk_sum_iter",),
        "__runtime_big_int__": ("RuskBigInt",),
        "__runtime_extended_sequences__": ("RuskIntArray", "RuskBits"),
        "__runtime_int_lazy_segtree__": ("RuskIntLazySegTreeKernel",),
        "__runtime_ordered__": ("RuskOrderedEntries",),
        "__runtime_suffix_array__": ("RuskSuffixIndices",),
        "__runtime_persistent_segment_tree__": ("RuskPersistentSegTreeNode",),
        "__runtime_compress__": ("RuskCompress",),
        "__runtime_modint__": ("RuskModInt",),
    }
    for dependency, markers in runtime.items():
        code = compile_source(symbol("Probe", dependency))
        for marker in markers:
            assert marker.encode() in code, (dependency, marker)
    compile_source(symbol("Probe", ",".join(runtime)) + 'wt 42;')
    program = project / "prelude"
    subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", target, "-o", program],
                   cwd=project, check=True, timeout=120)
    assert subprocess.check_output([program], cwd=project, timeout=10) == b"42\n"

    # An extern declaration can be valid Rusk yet fail at C++ name lookup.
    compile_source('extern fn broken(x:Int)->Int { cpp_name:"missing_native_definition", code:"", }\n'
                   'wt broken(1);')
    failure = subprocess.run([os.environ.get("CXX") or "c++", "-std=c++20", "-fsyntax-only", target],
                             cwd=project, capture_output=True, timeout=120)
    assert failure.returncode > 0 and b"missing_native_definition" in failure.stderr, failure

    graph = symbol("Alpha", "Beta,Zeta") + symbol("Beta", "Zeta") + symbol("Zeta")
    code = compile_source(graph).splitlines()
    marks = [b"inline int sym_Zeta;", b"inline int sym_Beta;", b"inline int sym_Alpha;"]
    assert all(code.count(mark) == 1 for mark in marks)
    assert list(map(code.index, marks)) == sorted(map(code.index, marks))
    compile_source(graph + symbol("Alpha"), b"duplicate symbol")
    for deps in ["", "a b", "a;other", "a::other"]:
        compile_source(symbol("Root", deps), b"invalid native symbol dependency")
    compile_source(symbol("Root", "a,a"), b"duplicate native symbol dependency")
    compile_source(symbol("Root", "Missing"), b"unknown native symbol dependency 'Missing'")
    compile_source(symbol("Alpha", "Beta") + symbol("Beta", "Alpha"), b"Alpha -> Beta -> Alpha")
    # The embedded prelude also consumes symbols and edges. These user
    # declarations alone exceed each limit, independently of its size.
    includes = []
    for start in range(0, 4097, 512):
        part = project / f"part{start}.rusk"
        part.write_text("".join(symbol(f"AAA{i}") for i in range(start, min(start + 512, 4097))))
        includes.append(f'include "{part.name}";')
    compile_source("".join(includes), b"native symbol limit")
    leaves = [f"leaf{i}" for i in range(256)]
    deps = ",".join(leaves)
    graph = "".join(map(symbol, leaves)) + "".join(symbol(f"node{i}", deps) for i in range(257))
    compile_source(graph, b"native symbol dependency work limit")
    print("compatibility CLI: resource lists, dependencies and limits passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rusk", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="rusk-compat-resources-") as directory:
        verify(args.rusk.resolve(), Path(directory).resolve())
