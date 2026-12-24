"""Build a complete GitHub Pages artifact from the working tree and release tags."""
import argparse
from html import escape, unescape
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

from mkdocs.commands.build import build
from mkdocs.config import load_config
from mkdocs.plugins import BasePlugin

from documentation_inventory import ARCHIVED, ROUTES

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / 'target' / 'docs-site'
RELEASE = re.compile(r'v\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?')


def archived_function_links(html, source):
    """0.1.x reported line numbers after expanding multiline declarations."""
    functions = {}
    entry = re.compile(
        r'(<pre><code class="language-text">(?:extern )?fn (\w+)\b'
        r'(?:(?!</section>).)*?/lib/([^"#]+[.]rusk)#L)(\d+)'
        r'(">定義 <code>\3:)(\4)(</code>)', re.S)

    def correct(match):
        prefix, name, module, _, label, _, end = match.groups()
        if module not in functions:
            lines = (source / 'lib' / unescape(module)).read_text().splitlines()
            declarations = {}
            for number, line in enumerate(lines, 1):
                if decl := re.match(r'(?:extern )?fn (\w+)\b', line):
                    declarations.setdefault(decl[1], []).append(number)
            functions[module] = declarations
        # The archived API preserves declaration order within each overload set.
        line = functions[module][name].pop(0)
        return f'{prefix}{line}{label}{line}{end}'

    return entry.sub(correct, html)


class ReleaseLinks(BasePlugin):
    def __init__(self, revision, version, source):
        self.source = source
        self.revision = revision
        self.version = version

    def on_page_markdown(self, markdown, *, page, config, files):
        if self.version != 'v0.1.0':
            return markdown

        # Retarget references in the published guide without changing the source tag.
        gamma_archive = 'https://github.com/shogo314/rusk_c'
        gamma_tip = '4e74541bd859a9cce38a61ee97b5f641bcb63daa'
        substitutions = {
            'https://github.com/shogo314/rusk_b_17/': f'{config.repo_url}/',
            f'{gamma_archive}/tree/main/verification/atcoder':
                f'{config.repo_url}/tree/{self.revision}/verification/atcoder',
            f'γ版の公開履歴と各版の配布物は[GitHub Releases]({gamma_archive}/releases)で確認できます。':
                f'γ版の開発履歴は[γ4 のリリース時点のコミット]({config.repo_url}/commit/{gamma_tip})からたどれます。',
            f'γ版の配布物は、当時の [shogo314/rusk_c の Releases]({gamma_archive}/releases) にあります。':
                'γ版の履歴は[開発記録](history.md)を参照してください。',
            '`shogo314/rusk_c` で公開候補': '公開前の検証ブランチで公開候補',
        }
        for original, replacement in substitutions.items():
            markdown = markdown.replace(original, replacement)
        return markdown

    def on_page_content(self, html, *, page, config, files):
        for view in ('blob', 'tree'):
            prefix = f'href="{config.repo_url}/{view}/'
            html = html.replace(prefix + 'main/', prefix + self.revision + '/')
        if self.version in ('v0.1.0', 'v0.1.1') and page.url == 'library/api/':
            html = archived_function_links(html, self.source)
        return html


def build_version(source, version, output):
    revision = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=source, text=True).strip()
    os.environ['GITHUB_SHA'] = revision  # Used by the API hook in the checked-out version.
    config = load_config(str(source / 'mkdocs.yml'), strict=True, site_dir=str(output / version))
    base = config.site_url or 'https://rusklang.github.io/rusk/'
    config.site_url = f"{base.rstrip('/')}/{version}/"
    config.extra['version'] = {'provider': 'mike'}
    if version != 'dev':
        config.edit_uri = f'blob/{revision}/docs/'
        config.plugins['release-links'] = ReleaseLinks(revision, version, source)
    print(f'Building {version} ({revision[:8]})', flush=True)
    config.plugins.on_startup(command='build', dirty=False)
    try:
        build(config)
    finally:
        config.plugins.on_shutdown()
    check_version(output, version, revision)


def check_version(output, version, revision):
    site = output / version
    api = (site / 'library/api/index.html').read_text(encoding='utf-8')
    if f'/blob/{revision}/lib/' not in api or '/blob/main/lib/' in api:
        raise ValueError(f'{version} API has missing or stale source links')
    home = (site / 'index.html').read_text(encoding='utf-8')
    if '"provider": "mike"' not in home and '"provider":"mike"' not in home:
        raise ValueError(f'{version} version selector is missing')


def redirect(page, destination):
    # Relative URLs also work when previewing Pages under another project prefix.
    target = os.path.relpath(destination.parent, page.parent) + '/'
    page.parent.mkdir(parents=True, exist_ok=True)
    page.write_text(
        '<!doctype html><html lang="ja"><meta charset="utf-8"><title>Rusk</title>\n'
        f'<script>location.replace({json.dumps(target)} + location.search + location.hash)</script>\n'
        f'<meta http-equiv="refresh" content="0;url={escape(target, quote=True)}">\n'
        f'<a href="{escape(target, quote=True)}">ドキュメントを開く</a></html>\n',
        encoding='utf-8',
    )


def assemble(output, tags, default):
    # Material reads the same versions.json format as mike.
    versions = [dict(version=v, title='dev（開発版）' if v == 'dev' else v,
                     aliases=['latest'] if v == default else []) for v in [*tags, 'dev']]
    (output / 'versions.json').write_text(json.dumps(versions, ensure_ascii=False) + '\n')
    for page in (output / default).rglob('index.html'):
        relative = page.relative_to(output / default)
        redirect(output / 'latest' / relative, page)
        redirect(output / relative, page)
    # A version-qualified link always keeps its historical meaning. Map the
    # unversioned spelling to the primary current guide when that guide exists.
    destinations = {}
    for version in ['dev', *tags]:
        for page in (output / version).rglob('index.html'):
            relative = page.relative_to(output / version)
            if (output / default / relative).exists():
                continue
            destinations.setdefault(relative, page)
    for relative, fallback in destinations.items():
        key = relative.parent.as_posix()
        if key not in ROUTES and key + '/index' in ROUTES:
            key += '/index'
        target = fallback
        if key in ROUTES and key not in ARCHIVED:
            primary = ROUTES[key].split()[0]
            current = output / default / ('' if primary == 'index' else primary) / 'index.html'
            if current.is_file():
                target = current
        redirect(output / relative, target)
        redirect(output / 'latest' / relative, target)
    shutil.copyfile(output / default / '404.html', output / '404.html')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--history', type=Path, required=True,
                        help='Trusted release checkout whose tagged MkDocs hooks will run')
    parser.add_argument('--preview-version', metavar='vX.Y.Z',
                        help='Build the working tree as the prospective latest release, without a tag')
    args = parser.parse_args()
    history = args.history.resolve()
    preview = args.preview_version
    if preview is not None and not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', preview):
        parser.error('preview version must be a stable release name such as v0.2.1')
    pinned = subprocess.check_output(
        ['git', 'rev-parse', 'refs/tags/v0.1.1^{commit}'], cwd=history, text=True,
    ).strip()
    if pinned != '053343c923d511be2cb94cc07d18a0c5c71cb151':
        parser.error('release history must include the original v0.1.1')
    tags = subprocess.check_output(
        ['git', '-c', 'versionsort.suffix=-', 'tag', '--sort=-v:refname', '--list', 'v[0-9]*'],
        cwd=history, text=True,
    ).splitlines()
    tags = [tag for tag in tags if RELEASE.fullmatch(tag)]
    if 'v0.1.0' not in tags or 'v0.1.1' not in tags:
        parser.error('fetch release tags before building the versioned documentation')
    default = next((tag for tag in tags if '-' not in tag), tags[0] if tags else 'dev')
    if preview:
        def version_tuple(name):
            return tuple(map(int, name[1:].split('.')))
        if preview in tags or version_tuple(preview) <= version_tuple(default):
            parser.error('preview must be newer than the latest release')
        default = preview
    # Keep unreleased pages out of the directory uploaded by the Pages workflow.
    destination = ROOT / 'target' / 'docs-preview' if preview else SITE
    SITE.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=SITE.parent) as staging, TemporaryDirectory() as temp:
        output = Path(staging)
        build_version(ROOT, 'dev', output)
        if preview:
            build_version(ROOT, preview, output)
        # Isolate each tag's MkDocs hooks and Rust sources; reuse compiled dependencies.
        if tags:
            # Each archived API must be generated by that version's own compiler.
            os.environ.pop('RUSK', None)
            repository = Path(temp) / 'repository'
            subprocess.run(['git', 'clone', '--quiet', '--no-checkout', str(history), repository], check=True)
            os.environ.setdefault('CARGO_TARGET_DIR', str(Path(temp) / 'cargo-target'))
            for tag in tags:
                checkout = Path(temp) / tag
                subprocess.run(['git', 'worktree', 'add', '--quiet', '--detach', checkout,
                                f'refs/tags/{tag}'], cwd=repository, check=True)
                build_version(checkout, tag, output)

        assemble(output, [preview, *tags] if preview else tags, default)
        if destination.exists():
            shutil.rmtree(destination)
        output.rename(destination)


if __name__ == '__main__':
    main()
