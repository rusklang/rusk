"""Check that the packaged Rusk can compile and run representative judge solutions."""

import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


ROOT = Path(__file__).resolve().parents[1]
CONTEST = ROOT / 'verification/atcoder/awc/awc0210'
ATCODER_SOURCE_LIMIT = 512 * 1024


def check_examples(compiler):
    samples = json.loads((CONTEST / 'samples.json').read_text(encoding='utf-8'))
    with TemporaryDirectory() as directory:
        for problem in ('awc0210_d', 'awc0210_e'):
            source = CONTEST / f'{problem}.rusk'
            cpp = Path(directory) / f'{problem}.cpp'
            executable = cpp.with_suffix('')
            subprocess.run([compiler, 'compile', source, '-o', cpp], check=True)
            text = cpp.read_text(encoding='utf-8')
            lines = [line for line in text.splitlines() if line.startswith('// Rusk source JSON: ')]
            if len(lines) != 1:
                raise SystemExit(f'{problem}: expected a single source comment')
            loaded = json.loads(lines[0].removeprefix('// Rusk source JSON: '))
            if loaded['text'] != source.read_text(encoding='utf-8'):
                raise SystemExit(f'{problem}: source comment does not preserve the original text')
            size = cpp.stat().st_size
            if size > ATCODER_SOURCE_LIMIT:
                raise SystemExit(f'{problem}: generated C++ exceeds the AtCoder limit at {size} bytes')
            subprocess.run(['g++', '-std=c++20', '-O2', cpp, '-o', executable], check=True)
            for index, sample in enumerate(samples[problem]['samples'], 1):
                result = subprocess.run([executable], input=sample['input'], text=True,
                                        capture_output=True, check=True)
                if result.stderr or result.stdout.split() != sample['output'].split():
                    raise SystemExit(f'{problem}: unexpected result on sample {index}')
            print(f'{problem}: {len(samples[problem]["samples"])} samples, {size} bytes')


if __name__ == '__main__':
    check_examples(Path(sys.argv[1]).resolve())
