"""Collect license notices for the Linux release archive."""

import json
from pathlib import Path
from shutil import copy2, copytree
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
TARGET = 'x86_64-unknown-linux-gnu'
NOTICE_PREFIXES = ('LICENSE', 'LICENCE', 'NOTICE', 'COPYRIGHT', 'COPYING', 'UNLICENSE')


def dependencies():
    metadata = json.loads(subprocess.check_output([
        'cargo', 'metadata', '--locked', '--format-version=1', '--filter-platform', TARGET,
    ], cwd=ROOT))
    packages = {package['id']: package for package in metadata['packages']}
    resolution = metadata['resolve']
    nodes = {node['id']: node for node in resolution['nodes']}
    pending = [resolution['root']]
    visited = set()
    while pending:
        package_id = pending.pop()
        if package_id in visited:
            continue
        visited.add(package_id)
        pending.extend(dep['pkg'] for dep in nodes[package_id]['deps']
                       if any(kind['kind'] is None for kind in dep['dep_kinds']))
    return {f'{packages[key]["name"]}-{packages[key]["version"]}': packages[key]
            for key in visited if key != resolution['root']}


def notice_files(package):
    directory = Path(package['manifest_path']).parent
    notices = {path for path in directory.iterdir()
               if path.is_file() and path.name.upper().startswith(NOTICE_PREFIXES)}
    if package['license_file']:
        notices.add(directory / package['license_file'])
    return notices


def collect(destination):
    packages = dependencies()
    sysroot = Path(subprocess.check_output(['rustc', '--print', 'sysroot'], text=True).strip())
    rust_notices = sysroot / 'share/doc/rust'
    apache = rust_notices / 'licenses/Apache-2.0.txt'
    fallbacks = {
        'parol-macros-1.0.0': ROOT / 'licenses/parol-macros-1.0.0-MIT',
        'parol_runtime-4.5.0': ROOT / 'licenses/parol_runtime-4.5.0-MIT',
        'scnr2-0.5.3': ROOT / 'licenses/scnr2-0.5.3-MIT',
        'scnr2_generate-0.5.3': ROOT / 'licenses/scnr2-0.5.3-MIT',
        'scnr2_macro-0.5.3': ROOT / 'licenses/scnr2-0.5.3-MIT',
        'syntree-0.18.0': apache,
        'xml_writer-0.4.0': apache,
    }
    inventory = ['License notices for Rusk binary dependencies', '']
    for name, package in sorted(packages.items()):
        notices = notice_files(package)
        if not notices and name == 'function_name-proc-macro-0.3.0':
            notices = notice_files(packages['function_name-0.3.0'])
        if not notices and name in fallbacks:
            notices.add(fallbacks[name])
        if not notices:
            raise SystemExit(f'Missing license notices for {name}')
        target = destination / name
        target.mkdir(parents=True)
        for notice in sorted(notices):
            copy2(notice, target / notice.name)
        inventory.extend([name, str(package['license'] or package['license_file']),
                          str(package['repository'] or package['source']), ''])

    rust = destination / 'rust-standard-library'
    copytree(rust_notices / 'licenses', rust / 'licenses')
    copy2(rust_notices / 'COPYRIGHT-library.html', rust)
    (destination / 'README.txt').write_text('\n'.join(inventory), encoding='utf-8')


if __name__ == '__main__':
    collect(Path(sys.argv[1]))
