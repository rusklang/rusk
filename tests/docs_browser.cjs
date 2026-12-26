/** Smoke test the generated site under the GitHub Pages project prefix. */
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const puppeteer = require("puppeteer-core");

const root = path.resolve(process.argv[2] || "target/docs-preview");
const versionsFile = path.join(root, "versions.json");
const versions = fs.existsSync(versionsFile) ? JSON.parse(fs.readFileSync(versionsFile)) : [];
const types = {".html": "text/html", ".js": "application/javascript", ".css": "text/css",
               ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png"};
const server = http.createServer((req, res) => {
  const url = new URL(req.url, "http://localhost");
  const file = path.resolve(root, decodeURIComponent(url.pathname.slice(6)) +
                            (url.pathname.endsWith("/") ? "index.html" : ""));
  if (!url.pathname.startsWith("/rusk/") || !file.startsWith(root + path.sep) ||
      !fs.existsSync(file) || !fs.statSync(file).isFile()) {
    return res.writeHead(404).end();
  }
  res.setHeader("Content-Type", types[path.extname(file)] || "application/octet-stream");
  fs.createReadStream(file).pipe(res);
});

async function check(browser) {
  const base = `http://127.0.0.1:${server.address().port}/rusk/`;
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(String(e)));
  await page.setRequestInterception(true);
  page.on("request", req => req.url().startsWith(base) || req.url().startsWith("data:")
    ? req.continue() : req.abort());
  await page.setViewport({width: 1440, height: 900});
  const listed = versions.map(v => v.version);
  const latest = listed.filter(v => /^v\d+\.\d+\.\d+$/.test(v))
    .sort((a, b) => b.localeCompare(a, "en", {numeric: true}))[0];
  const release = latest ? latest + "/" : "";
  if (versions.length) {
    assert.ok(listed.includes("v0.3.0"));
    if (path.basename(root) === "docs-preview") assert.equal(latest, "v0.3.1");
    assert.deepEqual(versions.filter(v => v.aliases.includes("latest")).map(v => v.version), [latest]);
    for (const alias of ["", "latest/"]) {
      await page.goto(base + alias + "?check=1#test");
      await page.waitForFunction(url => location.href === url, {}, base + release + "?check=1#test");
    }
    for (const [old, current] of [["reference/grammar/", release + "grammar/"],
                                  ["latest/reference/enums/", release + "types/"],
                                  ["development/extern/", "v0.1.1/development/extern/"],
                                  ["development/beta04/", "v0.1.1/development/beta04/"]]) {
      await page.goto(base + old + "?check=1#test");
      await page.waitForFunction(url => location.href === url, {}, base + current + "?check=1#test");
    }
    await page.goto(base + release);
    for (const v of [...listed.filter(v => v !== latest), latest]) {
      await page.waitForSelector(".md-version__current");
      assert.equal(await page.$$eval(".md-version__link", els => els.length), versions.length);
      await page.locator(".md-version__current").click();
      const link = `.md-version__link[href$="/${v}/"]`;
      await page.waitForSelector(link, {visible: true});
      await page.locator(link).click();
      await page.waitForFunction(path => location.pathname === path, {}, "/rusk/" + v + "/");
      await page.waitForSelector(".md-version__current");
      assert.equal(new URL(page.url()).pathname, "/rusk/" + v + "/");
      assert.ok((await page.$eval(".md-version__current", el => el.textContent)).includes(v));
      console.log("version", v);
    }
  }
  const candidate = versions.length && !listed.includes("v0.3.1") ? "dev/" : release;
  await page.goto(base + candidate);
  const search = "[data-md-component='search-query']";
  await page.waitForSelector(search, {visible: true});
  await page.type(search, "FenwickTree");
  await page.waitForSelector(".md-search-result__link", {visible: true});
  await page.click(search, {clickCount: 3});
  await page.keyboard.press("Backspace");
  await page.type(search, "THIR");
  await page.waitForSelector('.md-search-result__link[href*="compiler/"]', {visible: true});
  console.log("site search OK");

  await page.goto(base + candidate + "migration-0.3.1/");
  await page.waitForSelector("article h1");
  assert.match(await page.$eval("article h1", el => el.textContent), /0\.3\.0 から 0\.3\.1/);
  await page.click('article a[href$="#indexed-assignment"]');
  await page.waitForSelector("#indexed-assignment");
  assert.equal(new URL(page.url()).pathname, "/rusk/" + candidate + "semantics/");
  console.log("migration and indexed assignment OK");
  await page.goto(base + candidate + "library/api/?api=FenwickTree");
  await page.waitForSelector("[data-api-search][data-ready]");
  const visible = ".rusk-api-entry:not([hidden])";
  const shown = () => page.evaluate(selector => document.querySelectorAll(selector).length, visible);
  const filtered = await shown();
  assert.ok(filtered > 0 && filtered < 100);
  await page.click("[data-api-search] button");
  const all = await shown();
  assert.equal(all, 2324);
  await page.type("#rusk-api-query", "no_such_rusk_api");
  assert.equal(await shown(), 0);
  await page.click("[data-api-search] button");
  await page.type("#rusk-api-query", "ＦｅｎｗｉｃｋＴｒｅｅ");
  assert.equal(await shown(), filtered);
  await page.reload();
  await page.waitForSelector("[data-api-search][data-ready]");
  assert.equal(await shown(), filtered);
  // A link to a declaration hidden by the query must reveal its enclosing file.
  const hiddenId = await page.$eval(".rusk-api-file[hidden] .rusk-api-entry h3", el => el.id);
  await page.evaluate(id => { location.hash = id; }, hiddenId);
  await page.waitForFunction(() => !new URL(location.href).searchParams.has("api"));
  assert.equal(await shown(), all);
  assert.equal(await page.$eval("#rusk-api-query", el => el.value), "");
  await page.evaluate(() => { location.hash = "%ff"; });
  await page.type("#rusk-api-query", "FenwickTree");
  assert.equal(await shown(), filtered);
  // Switching mobile emulation reloads the page. Keep this last so the
  // entire API reference is only reloaded once for a viewport change.
  await page.setViewport({width: 390, height: 844, isMobile: true});
  await page.waitForSelector("[data-api-search][data-ready]");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  console.log("API search", filtered, "/", all);
  assert.deepEqual(errors, []);
}

(async () => {
  assert.ok(fs.existsSync(path.join(root, "index.html")), root);
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const browser = await puppeteer.launch({executablePath: process.env.CHROME_BIN, headless: true});
  try {
    await check(browser);
  } finally {
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; }).finally(() => server.close());
