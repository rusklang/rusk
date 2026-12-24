"""Exercise LazyFoldableArray on the three Library Checker max_random inputs (Linux)."""
import argparse
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import tomllib
from pathlib import Path

from allocation_counts import COUNTER, SYMBOLS

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'tests/benchmarks/range_affine_range_sum.rusk'
CXX = os.getenv('CXX', 'c++')
CLANG = os.getenv('CLANG', 'clang')


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def prepare(work, problems):
    problem = problems / 'data_structure/range_affine_range_sum'
    params = tomllib.loads((problem / 'info.toml').read_text())['params']
    if params['N_AND_Q_MAX'] != 500000 or params['MOD'] != 998244353:
        raise ValueError('Unexpected problem parameters')
    (work / 'gen').mkdir()
    shutil.copy(problem / 'gen/max_random.cpp', work / 'gen')
    (work / 'params.h').write_text(''.join(f'constexpr int {k} = {v};\n' for k, v in params.items()))
    run(CXX, '-std=c++20', '-O2', '-I', problems / 'common', work / 'gen/max_random.cpp', '-o', work / 'generate')
    run(CXX, '-std=c++20', '-O2', problem / 'sol/correct.cpp', '-o', work / 'correct')
    for seed in range(3):
        data = work / f'{seed}.in'
        with data.open('wb') as stream:
            run(work / 'generate', str(seed), stdout=stream)
        with data.open('rb') as stream, data.with_suffix('.out').open('wb') as answer:
            run(work / 'correct', stdin=stream, stdout=answer)


def prefixes(data):
    with data.open('rb') as stream:
        if stream.readline().split() != [b'500000', b'500000']:
            raise ValueError('unexpected dimensions')
        initial = stream.readline()
        queries = b''.join(stream.readline() for _ in range(1000))
        if queries.count(b'\n') != 1000:
            raise ValueError('missing queries')
    return (b'500000 0\n' + initial, b'500000 1000\n' + initial + queries)


def measure(work, rusk, backend, repeats):
    source = work / ('main.ll' if backend == 'llvm-ir' else 'main.cpp')
    compiler = [CLANG, '-Wno-override-module'] if backend == 'llvm-ir' else [CXX, '-std=c++20', '-pedantic-errors']
    run(rusk, 'transpile', SOURCE, '--target', backend, '-o', source)
    run(*compiler, '-O2', '-c', source, '-o', work / 'main.o')
    run(CXX, work / 'main.o', '-lm', '-o', work / 'main')
    run(CXX, work / 'main.o', work / 'count.o', *(f'-Wl,--wrap={s}' for s in SYMBOLS),
        '-lm', '-o', work / 'probe')
    passed = True
    for seed in range(3):
        elapsed, rss, cpu = [], [], []
        data = work / f'{seed}.in'
        passed &= check_allocations(work, backend, data)
        expected = data.with_suffix('.out').read_bytes()
        for _ in range(repeats):
            with data.open('rb') as stream:
                proc = run('/usr/bin/time', '-f', '%e %M %U %S', work / 'main', stdin=stream,
                           env={**os.environ, 'LC_ALL': 'C'}, capture_output=True)
            if proc.stdout != expected:
                raise RuntimeError(f'wrong answer on seed {seed}')
            seconds, kib, user, system = proc.stderr.split()
            cpu.append(round(float(user) + float(system), 2))
            elapsed.append(float(seconds))
            rss.append(int(kib))
        median = statistics.median(elapsed)
        print(backend, 'seed', seed, 'seconds', elapsed, 'median', median, 'cpu seconds', cpu, 'peak KiB', max(rss), flush=True)
        passed &= median <= 3 and max(rss) <= 80 * 1024
    return passed


def check_allocations(work, backend, path):
    counts = []
    for data in prefixes(path):
        expected = run(work / 'correct', input=data, capture_output=True).stdout
        probe = run(work / 'probe', input=data, capture_output=True)
        if probe.stdout != expected:
            raise RuntimeError('allocation probe output mismatch')
        counts.append(int(probe.stderr))
    print(backend, path.name, 'allocations (init, init + 1000 queries)', counts, flush=True)
    return counts[0] == counts[1] and counts[0] > 0


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rusk', type=Path, default=ROOT / 'target/release/rusk')
    parser.add_argument('--problems', type=Path, default=Path.home() / '.cache/online-judge-tools/library-checker-problems')
    parser.add_argument('--backend', choices=['llvm-ir', 'cpp'], action='append')
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--check', action='store_true', help='fail if performance targets are missed')
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error('repeats must be positive')
    print(platform.platform(), 'cpu affinity', sorted(os.sched_getaffinity(0)), flush=True)
    for command in (args.rusk.resolve(), CLANG, CXX):
        print(command, run(command, '--version', capture_output=True, text=True).stdout.splitlines()[0], flush=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        prepare(work, args.problems)
        (work / 'count.c').write_text(COUNTER)
        run(CLANG, '-c', work / 'count.c', '-o', work / 'count.o')
        results = [measure(work, args.rusk.resolve(), backend, args.repeats)
                   for backend in (args.backend or ['llvm-ir', 'cpp'])]
        if args.check and not all(results):
            raise SystemExit('LazyFoldableArray performance targets missed')
