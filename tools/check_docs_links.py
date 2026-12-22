"""Validate rendered documentation paths, fragments and local source references."""
import argparse
from collections import defaultdict
from html.parser import HTMLParser
from pathlib import Path
import re
import subprocess
from urllib.parse import unquote, urljoin, urlsplit

ROOT = Path(__file__).resolve().parents[1]
BASE = "https://rusklang.github.io/rusk/"


class Page(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids = set()
        self.links = set()

    def handle_starttag(self, tag, attrs):
        params = dict(attrs)
        if "id" in params:
            self.ids.add(params["id"])
        if tag in {"a", "script", "img", "link", "source"}:
            link = params.get("href") if tag in {"a", "link"} else params.get("src")
            if link and params.get("rel") != "canonical":
                self.links.add(link)


def source_length(revision, path):
    """Return a file's line count, zero for a directory, or None if missing."""
    if revision == "main":
        target = ROOT / path
        if not target.exists():
            return None
        return len(target.read_bytes().splitlines()) if target.is_file() else 0
    # Release pages point into a particular commit. A file can be renamed,
    # deleted or shortened in the working tree after that release.
    obj = f"{revision}:{path}"
    kind = subprocess.run(["git", "cat-file", "-t", obj], cwd=ROOT, capture_output=True)
    if kind.returncode:
        return None
    if kind.stdout.strip() == b"tree":
        return 0
    data = subprocess.check_output(["git", "cat-file", "blob", obj], cwd=ROOT)
    return len(data.splitlines())


def check(site):
    pages = {}
    problems = defaultdict(set)
    sources = {}
    for path in site.rglob("*.html"):
        name = path.relative_to(site).as_posix()
        if path.name == "404.html":
            continue
        page = pages[name] = Page()
        page.feed(path.read_text(encoding="utf-8"))
    if not pages:
        raise ValueError(f"No HTML in {site}")
    for name, page in pages.items():
        for href in page.links:
            url = urlsplit(urljoin(BASE + name, href))
            path, anchor = unquote(url.path), unquote(url.fragment)
            if url.netloc == "github.com":
                match = re.fullmatch(r"/rusklang/rusk/(?:blob|tree)/(main|[a-f0-9]{40})/(.+)", path)
                if match:
                    key = match.groups()
                    if key not in sources:
                        sources[key] = source_length(*key)
                    lines = sources[key]
                    if lines is None or (re.fullmatch(r"L\d+", anchor)
                                         and not 1 <= int(anchor[1:]) <= lines):
                        problems[name].add(href)
            if url.netloc != "rusklang.github.io" or not path.startswith("/rusk/"):
                continue
            target = path[len("/rusk/"):]
            if not target or target.endswith("/"):
                target += "index.html"
            if not (site / target).exists():
                problems[name].add(href)
            elif anchor and target in pages and anchor not in pages[target].ids:
                problems[name].add(href)
    if problems:
        for name, refs in sorted(problems.items()):
            print(name, *sorted(refs), sep="\n  ")
        raise ValueError(f"Broken links on {len(problems)} pages")
    print(f"Checked {len(pages)} HTML pages, {sum(len(p.links) for p in pages.values())} links, "
          f"{len(sources)} source paths")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", nargs="?", type=Path, default=ROOT / "target/site")
    check(parser.parse_args().site)
