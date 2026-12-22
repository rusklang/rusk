"""Render the embedded Rusk API at MkDocs build time."""
import os
import re
from pathlib import Path
import subprocess

from mkdocs.exceptions import PluginError
from mkdocs.structure.files import File


ROOT = Path(__file__).resolve().parents[1]


def searchable_reference(markdown):
    output = []
    file_open = False
    entry_open = False
    fence = None
    for line in markdown.splitlines():
        marker = re.match(r'^(`{3,}|~{3,})', line)
        if marker:
            delimiter = marker.group(1)
            if fence is None:
                fence = delimiter
            elif (delimiter[0] == fence[0] and len(delimiter) >= len(fence)
                  and not line[len(delimiter):].strip()):
                fence = None
        if fence is None and re.fullmatch(r'## `[^`]+\.rusk(?:-api)?`', line):
            if entry_open:
                output.append('\n</section>\n')
                entry_open = False
            if file_open:
                output.append('\n</section>\n')
            else:
                output.append('''
<form class="rusk-api-search" role="search" aria-label="API検索" data-api-search hidden>
  <label for="rusk-api-query">APIを検索</label>
  <div class="rusk-api-search-controls">
    <input id="rusk-api-query" type="search" name="api" autocomplete="off"
           placeholder="名前・署名・説明で検索" aria-describedby="rusk-api-status">
    <button type="reset">クリア</button>
  </div>
  <p id="rusk-api-status" role="status" aria-live="polite"></p>
</form>
''')
            output.append('\n<section class="rusk-api-file" markdown="1">\n')
            file_open = True
        entry = re.fullmatch(r'### `([^`]+)` \{ #(api-[a-z0-9-]+) \}', line)
        if fence is None and entry:
            if entry_open:
                output.append('\n</section>\n')
            output.append('\n<section class="rusk-api-entry" markdown="1">\n')
            entry_open = True
        # md_in_html parses <? as a processing instruction before Markdown
        # sees inline code. Preserve the operator and the following sections.
        if fence is None:
            line = re.sub(r"`<([?]=?)`", r"<code>&lt;\1</code>", line)
        output.append(line)
    if entry_open:
        output.append('\n</section>\n')
    if file_open:
        output.append('\n</section>\n')
    return '\n'.join(output) + '\n'


def on_files(files, config):
    revision = os.environ.get('GITHUB_SHA', 'main')
    source_url = f"{config.repo_url.rstrip('/')}/blob/{revision}/lib"
    command = [os.environ["RUSK"]] if os.environ.get("RUSK") else [
        "cargo", "run", "--quiet", "--locked", "--",
    ]
    try:
        api = subprocess.run(
            [*command, 'doc', '--source-url', source_url],
            cwd=ROOT, check=True, stdout=subprocess.PIPE,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        raise PluginError(f"Rusk API reference generation failed: {error}") from error
    files.append(File.generated(
        config, 'library/api.md', content=searchable_reference(api.stdout.decode('utf-8')),
    ))
    return files

def on_page_markdown(markdown, page, config, files):
    # The same guides are also read directly from the repository.
    if page.file.src_uri in ("grammar.md", "operators.md", "semantics.md", "patterns.md"):
        # GitHub needs escaped pipes inside table code spans. Python-Markdown
        # treats them as ordinary code and would show the backslash.
        markdown = re.sub(r"^\|.*$", lambda line: line[0].replace(r"\|", "|"), markdown, flags=re.M)
    if "/" in page.file.src_uri:
        return markdown
    revision = os.environ.get('GITHUB_SHA', 'main')
    base = config.repo_url.rstrip('/')
    return re.sub(r'\]\(\.\./([^)]+)\)',
                  lambda m: f"]({base}/{'tree' if m[1].endswith('/') else 'blob'}/{revision}/{m[1]})",
                  markdown)
