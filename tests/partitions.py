"""Deterministic, one-based partitions of the Rusk 0.2.1 verification suites."""
import argparse
from pathlib import Path
import re


def shard_value(value):
    if not re.fullmatch(r"[1-9][0-9]*/[1-9][0-9]*", value):
        raise argparse.ArgumentTypeError("expected a positive shard index/count")
    index, count = map(int, value.split("/"))
    if index > count:
        raise argparse.ArgumentTypeError("shard index exceeds shard count")
    return index, count


def select(names, shard=None):
    names = list(dict.fromkeys(names))
    index, count = shard or (1, 1)
    if not 1 <= index <= count <= len(names):
        raise ValueError(f"cannot split {len(names)} groups into {count} nonempty shards")
    return names[index - 1::count]


def program_names():
    return sorted(path.name for path in Path("tests/cases").iterdir() if path.is_dir())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--shard", type=shard_value)
    args = parser.parse_args()
    try:
        for name in select(program_names(), args.shard):
            print(f"tests/cases/{name}/")
    except ValueError as error:
        parser.error(str(error))
