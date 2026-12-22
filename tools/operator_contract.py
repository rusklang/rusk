"""Expected type checking for the typed-operand probes, independent of compiler output."""
from itertools import product


def accepted(types, legacy=False):
    cases = set()

    def allow(left, ops, right=""):
        cases.update((left, op, right) for op in ops.split())

    def arithmetic(left, ops, right):
        allow(left, ops, right)
        allow(left, " ".join(op + "=" for op in ops.split()), right)

    for ty in types:
        allow(ty, "=", ty)
    truth = ("Int", "Int128", "Bool", "Char", "Str", "Vec<Int>", "Option<Int>")
    for ty in truth:
        allow(ty, "!")
    for a, b in product(truth, repeat=2):
        allow(a, "&& ||", b)

    for ty in ("Int", "Int128"):
        allow(ty, "+ - ~")
        arithmetic(ty, "+ - * / % & | ^", ty)
        arithmetic(ty, "** << >>", "Int")
    allow("Float", "+ -")
    arithmetic("Float", "+ - * / **", "Float")
    arithmetic("Char", "+ -", "Int")
    allow("Char", "-", "Char")
    allow("Option<Int>", "?!")
    allow("Option<Int>", "??", "Int")
    allow("Int", ".." if legacy else ".. ..=", "Int")
    for ty in ("Str", "Vec<Int>"):
        arithmetic(ty, "+", ty)
        allow(ty, "[]", "Int")

    ordered = ["Int", "Int128", "Bool", "Char", "Str", "Vec<Int>", "Float"]
    if legacy:
        allow("Option<Int>", "== !=", "Option<Int>")
    else:
        ordered.extend(["Option<Int>", "Unit", "(Int, Bool)", "Ordering"])
        mod = "ModInt998244353"
        allow(mod, "- ?!")
        arithmetic(mod, "+ - * /", mod)
        arithmetic(mod, "+ - * / **", "Int")
        allow("Int", "+ - * /", mod)
        allow(mod, "== !=", mod)
        for ty in ("StaticArray<Int, 2>", "Array<Int>", "PersistentArray<Int>",
                   "SparseArray<Int>", "DynamicSequence<Int>"):
            allow(ty, "[]", "Int")
        for ty in ("Str", "Vec<Int>", "StaticArray<Int, 2>", "Array<Int>"):
            for key in ("Range", "RangeFrom", "RangeInclusive"):
                allow(ty, "[]", key)
    for ty in ordered:
        allow(ty, "== != < <= > >=", ty)
        arithmetic(ty, "<? >?", ty)
        if ty != "Float":
            allow(ty, "<=>", ty)
    return cases


def verify(rows, types, legacy=False):
    expected = accepted(types, legacy)
    actual = {(left, op, right) for left, op, right, status, _ in rows if status == "accepted"}
    if expected != actual:
        raise ValueError(f"unexpected rejection: {sorted(expected - actual)}\n"
                         f"unexpected acceptance: {sorted(actual - expected)}")
