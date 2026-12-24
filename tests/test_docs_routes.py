"""Verify URL routing independently of the optional release checkouts."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from build_versioned_docs import archived_function_links, assemble
from documentation_inventory import ARCHIVED, ROUTES


class ReleaseRoutes(unittest.TestCase):
    def test_archived_source_links_follow_overloads_in_declaration_order(self):
        def entry(n):
            return (f'<pre><code class="language-text">fn get(x)</code></pre>'
                    f'<a href="/lib/tree.rusk#L{n}">定義 <code>tree.rusk:{n}</code></a></section>')

        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "lib").mkdir()
            (root / "lib/tree.rusk").write_text(
                "// old\nfn get(x:Int){}\n\nextern fn get(x:Bool){}\n")
            html = archived_function_links(entry(3) + entry(6), root)
            self.assertEqual(html, entry(2) + entry(4))

    def test_original_links_prefer_current_guides_and_preserve_archives(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            old = root / "v0.1.1"
            previous = root / "v0.2.4"
            current = root / "v0.3.0"
            previous_api = previous / "library/api/index.html"
            previous_api.parent.mkdir(parents=True)
            previous_api.write_text("0.2.4 API")
            old_pages = (ROOT / "compatibility/0.1.1/pages.txt").read_text().splitlines()
            paths = [p[5:-3] for p in old_pages if p.startswith("docs/")] + ["library/api"]
            for key in paths:
                page = old / key.removesuffix("/index") / "index.html"
                if key == "index":
                    page = old / "index.html"
                page.parent.mkdir(parents=True, exist_ok=True)
                page.write_text("original")
            for key in ["index", "library/api", *(p.stem for p in (ROOT / "docs").glob("*.md"))]:
                page = current / ("" if key == "index" else key) / "index.html"
                page.parent.mkdir(parents=True, exist_ok=True)
                page.write_text("current")
            (current / "404.html").write_text("404")
            assemble(root, ["v0.3.0", "v0.2.4", "v0.1.1"], "v0.3.0")
            self.assertEqual(previous_api.read_text(), "0.2.4 API")
            versions = json.loads((root / "versions.json").read_text())
            self.assertEqual([v["version"] for v in versions if "latest" in v["aliases"]], ["v0.3.0"])
            for key in paths:
                historical = key in ARCHIVED or "/beta" in key
                relative = "" if key == "index" else key.removesuffix("/index")
                target = relative if historical else ROUTES[key].split()[0]
                expected = (old if historical else current) / ("" if target == "index" else target)
                self.assertEqual((old / relative / "index.html").read_text(), "original")
                for prefix in [root, root / "latest"]:
                    page = prefix / relative / "index.html"
                    body = page.read_text()
                    destination = json.loads(body.split("location.replace(")[1].split(" + location.search")[0])
                    self.assertEqual((page.parent / destination).resolve(), expected, key)
                    self.assertIn("location.search + location.hash", body)
