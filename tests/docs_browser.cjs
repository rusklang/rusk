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
  const release = versions.length ? "v0.3.0/" : "";
  if (versions.length) {
    assert.equal(versions.find(v => v.aliases.includes("latest")).version, "v0.3.0");
    for (const alias of ["", "latest/"]) {
      await page.goto(base + alias + "?check=1#test");
      await page.waitForFunction(url => location.href === url, {}, base + release + "?check=1#test");
    }
    for (const [old, current] of [["reference/grammar/", "v0.3.0/grammar/"],
                                  ["latest/reference/enums/", "v0.3.0/types/"],
                                  ["development/extern/", "v0.1.1/development/extern/"],
                                  ["development/beta04/", "v0.1.1/development/beta04/"]]) {
      await page.goto(base + old + "?check=1#test");
      await page.waitForFunction(url => location.href === url, {}, base + current + "?check=1#test");
    }
    await page.goto(base + release);
    for (const v of ["v0.1.1", ...versions.map(v => v.version).filter(v => v.startsWith("v0.0.")),
                     "v0.2.0", "v0.2.1", "v0.2.2", "v0.2.3", "v0.2.4", "v0.1.0", "dev", "v0.3.0"]) {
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
  await page.goto(base + release + "library/api/?api=FenwickTree");
  await page.waitForSelector("[data-api-search][data-ready]");
  const visible = ".rusk-api-entry:not([hidden])";
  const shown = () => page.$$eval(visible, els => els.length);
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
  await page.setViewport({width: 390, height: 844, isMobile: true});
  await page.waitForSelector("[data-api-search][data-ready]");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  console.log("API search", filtered, "/", all);
  await page.setViewport({width: 1440, height: 900});
  await page.goto(base + release);
  const search = "[data-md-component='search-query']";
  await page.waitForSelector(search, {visible: true});
  await page.type(search, "FenwickTree");
  await page.waitForSelector(".md-search-result__link", {visible: true});
  assert.deepEqual(errors, []);
  console.log("site search OK");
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
