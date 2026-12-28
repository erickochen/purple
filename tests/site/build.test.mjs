// Guards of the site build, run against a small fixture tree.
import test from "node:test";
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync } from "node:fs";
import { rmSync } from "node:fs";
import { writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "../../scripts/site/build.mjs";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const ROWS = 36;
// One byte over the build's limit of 4 MiB.
const OVERSIZED_BYTES = 4 * 1024 * 1024 + 1;
const PAGE = [
  "<html><style>__UI_MONO_FONT_CSS__</style>",
  '<div data-src="/demo.json?v=__DEMO_HASH__">',
  "<svg>__DEMO_FIRST_FRAME__</svg></div>",
  '<span class="stars">__STARS__</span>',
  "<p>v__VERSION__ __DATE__</p>",
  "<script>__DEMO_SCRIPT__</script></html>",
].join("\n");
const WORKER = [
  "const INSTALL_SCRIPT = ``;",
  "const LANDING_PAGE = ``;",
  "const LLMS_TXT = ``;",
  "const LLMS_FULL_TXT = ``;",
  "const SITEMAP = ``;",
  "const DEMO_JSON = ``;",
  "const DEMO_HASH = ``;",
  "const INDEXNOW_KEY = ``;",
].join("\n");
// Every character the build has to escape inside a template literal.
const TRICKY = "back\\slash `tick` ${dollar} $& end";
const CONSTANTS = [
  "INSTALL_SCRIPT", "LANDING_PAGE", "LLMS_TXT", "LLMS_FULL_TXT", "SITEMAP",
  "DEMO_JSON", "DEMO_HASH", "INDEXNOW_KEY",
].join(", ");

// Runs the generated worker source and hands back its constants.
function evaluate(out) {
  return new Function(`${out}\nreturn { ${CONSTANTS} };`)();
}

function bundle() {
  const page = (name) => ({
    name,
    states: [{ rows: Array(ROWS).fill(0), j: 0, k: 0, v: 0, regions: [] }],
    jump: Array(ROWS).fill(0),
    help: Array(ROWS).fill(0),
  });
  const names = ["hosts", "tunnels", "containers", "snippets", "keys", "ai"];
  return {
    version: 2, cols: 120, rows: ROWS, cell_w: 9, cell_h: 19, pad: 14,
    elements: ['<text x="0" y="15">$& row</text>'],
    rows_table: [[0]],
    pages: names.map(page),
  };
}

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "purple-site-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const dir of ["site", "assets/demo", "assets/fonts"]) {
    mkdirSync(join(root, dir), { recursive: true });
  }
  writeFileSync(join(root, "Cargo.toml"), 'version = "1.2.3"\n');
  mkdirSync(join(root, "site", "docs"), { recursive: true });
  writeFileSync(join(root, "site", "docs", "llms-intro.md"),
    "purple __VERSION__ __DATE_HUMAN__\n");
  const docs = join(root, "site", "dist", "docs");
  mkdirSync(docs, { recursive: true });
  writeFileSync(join(docs, "pages.json"), JSON.stringify([
    { id: "index", title: "Start", description: "Where to begin.",
      source: "src/content/docs/index.md", pageType: "splash" },
  ]));
  writeFileSync(join(docs, "llms-full.txt"),
    "# Start\n\n> Where to begin.\n\nall of purple");
  writeFileSync(join(docs, "index.html"),
    '<title>Start</title><link rel="canonical" href="x"/>' +
    '<link rel="alternate" type="text/markdown" href="/docs/index.md"/>');
  const content = join(root, "site", "docs", "src", "content", "docs");
  mkdirSync(content, { recursive: true });
  writeFileSync(join(content, "index.md"), "all of purple\n");
  writeFileSync(join(root, "site", "install.sh"), "VERSION=__VERSION__\n");
  writeFileSync(join(root, "site", "page.html"), PAGE);
  writeFileSync(join(root, "site", "worker.ts"), WORKER);
  writeFileSync(join(root, "site", "indexnow-key.txt"), "0123abcd\n");
  cpSync(join(repo, "site", "demo.js"), join(root, "site", "demo.js"));
  writeFileSync(join(root, "assets/demo/demo.json"), JSON.stringify(bundle()));
  writeFileSync(join(root, "assets/fonts/ui-mono-regular.woff2"), "regular");
  writeFileSync(join(root, "assets/fonts/ui-mono-bold.woff2"), "bold");
  return root;
}

function run(root, env = {}) {
  const outPath = join(root, "out.ts");
  const result = build({ repoRoot: root, env, outPath, lastmodOf: () => null });
  return { result, out: readFileSync(outPath, "utf8") };
}

test("the build embeds the page, the first frame and the bundle", (t) => {
  const { result, out } = run(fixture(t));
  assert.equal(result.version, "1.2.3");
  assert.match(result.demoHash, /^[0-9a-f]{12}$/);
  assert.ok(out.includes(`/demo.json?v=${result.demoHash}`));
  assert.ok(out.includes('<g transform="translate(14,14)">'));
  assert.ok(out.includes("createDemo"), "demo script is inlined");
  assert.ok(out.includes("font-family:'JetBrains Mono'"));
  assert.ok(!/__[A-Z][A-Z_]*__/.test(out));
});

test("the generated worker holds every document unchanged", (t) => {
  const root = fixture(t);
  writeFileSync(join(root, "site", "docs", "llms-intro.md"), `${TRICKY}\n`);
  writeFileSync(join(root, "site", "dist", "docs", "llms-full.txt"),
    `# Start\n\n${TRICKY}`);
  const raw = readFileSync(join(root, "assets/demo/demo.json"), "utf8");
  const { result, out } = run(root);
  const worker = evaluate(out);
  assert.ok(worker.LLMS_TXT.startsWith(`${TRICKY}\n\n## Docs\n`));
  assert.equal(worker.LLMS_FULL_TXT, `# Start\n\n${TRICKY}\n`);
  assert.equal(worker.DEMO_JSON, raw);
  assert.equal(worker.DEMO_HASH, result.demoHash);
  assert.equal(worker.INSTALL_SCRIPT, "VERSION=1.2.3\n");
  // The row is unescaped only in the page, so this checks the first frame.
  const row = '<g transform="translate(14,14)"><text x="0" y="15">$& row</text>';
  assert.ok(worker.LANDING_PAGE.includes(row));
});

test("the build puts the logos in the page", (t) => {
  const root = fixture(t);
  const svg = '<svg fill="#fff"><title>100% `a`</title></svg>\n';
  const png = Buffer.from([0x89, 0x50, 0x4e, 0x47]);
  writeFileSync(join(root, "site", "page.html"),
    `${PAGE}<img src="logos/a.svg"><img src="logos/b.png">`);
  mkdirSync(join(root, "site", "logos"));
  writeFileSync(join(root, "site", "logos", "a.svg"), svg);
  assert.throws(() => run(root), /site\/logos\/b\.png is missing/);
  writeFileSync(join(root, "site", "logos", "b.png"), png);
  const page = evaluate(run(root).out).LANDING_PAGE;
  const [, text] = page.match(/src="data:image\/svg\+xml,([^"]+)"/);
  const [, data] = page.match(/src="data:image\/png;base64,([^"]+)"/);
  assert.equal(decodeURIComponent(text), svg);
  assert.deepEqual(Buffer.from(data, "base64"), png);
});

test("the build fails on a logo it cannot put in the page", (t) => {
  const root = fixture(t);
  const sources = [
    'src="logos/a.webp"', 'src="logos/a.SVG"', "src='logos/a.svg'",
    'src="./logos/a.svg"', 'src="/logos/a.svg"',
  ];
  for (const source of sources) {
    writeFileSync(join(root, "site", "page.html"), `${PAGE}<img ${source}>`);
    assert.throws(() => run(root), /write a logo as/, source);
  }
});

test("every logo entry has a file and every file is on the page", () => {
  const html = readFileSync(join(repo, "site", "page.html"), "utf8");
  const lists = [...html.matchAll(/<ul class="logos[^"]*">([\s\S]*?)<\/ul>/g)];
  const entries = lists.flatMap((list) => list[1].match(/<li>.*?<\/li>/g));
  const used = entries.map((entry) => {
    const match = entry.match(/^<li><img src="logos\/([^"]+)" alt="">[^<]+<\/li>$/);
    assert.ok(match, `${entry} has a logo and a name`);
    return match[1];
  });
  assert.ok(used.length > 0);
  assert.deepEqual(used.sort(), readdirSync(join(repo, "site", "logos")).sort());
});

test("the build embeds the IndexNow key without its newline", (t) => {
  const { out } = run(fixture(t));
  assert.equal(evaluate(out).INDEXNOW_KEY, "0123abcd");
});

// An empty key would make the Worker answer on "/.txt".
test("the build fails on an empty IndexNow key", (t) => {
  const root = fixture(t);
  writeFileSync(join(root, "site", "indexnow-key.txt"), "\n");
  assert.throws(() => run(root), /indexnow-key\.txt is empty/);
});

test("the star count is baked in when given and left out otherwise", (t) => {
  const root = fixture(t);
  const empty = '<span class="stars"></span>';
  assert.ok(run(root).out.includes(empty));
  assert.ok(run(root, { PURPLE_GITHUB_STARS: "" }).out.includes(empty));
  const { out } = run(root, { PURPLE_GITHUB_STARS: "826" });
  assert.ok(out.includes('<span class="stars">826</span>'));
  assert.throws(() => run(root, { PURPLE_GITHUB_STARS: "many" }), /STARS/);
});

test("the build fails on a missing bundle", (t) => {
  const root = fixture(t);
  rmSync(join(root, "assets/demo/demo.json"));
  assert.throws(() => run(root), /demo\.json is missing/);
});

test("the build fails on an oversized bundle", (t) => {
  const root = fixture(t);
  const path = join(root, "assets/demo/demo.json");
  writeFileSync(path, " ".repeat(OVERSIZED_BYTES));
  assert.throws(() => run(root), /over the limit/);
});

test("the build fails on a bundle of another version", (t) => {
  const root = fixture(t);
  writeFileSync(
    join(root, "assets/demo/demo.json"),
    JSON.stringify({ ...bundle(), version: 1 }),
  );
  assert.throws(() => run(root), /version 1, not 2/);
});

test("the build fails on a bundle that is not the full demo", (t) => {
  const root = fixture(t);
  const partial = bundle();
  partial.pages = partial.pages.slice(4, 5);
  writeFileSync(join(root, "assets/demo/demo.json"), JSON.stringify(partial));
  assert.throws(() => run(root), /pages/);
});

test("the build fails on a frame of another size", (t) => {
  const root = fixture(t);
  writeFileSync(
    join(root, "assets/demo/demo.json"),
    JSON.stringify({ ...bundle(), cols: 100 }),
  );
  assert.throws(() => run(root), /1108 by 712/);
});

test("the build fails on an unresolved placeholder", (t) => {
  const root = fixture(t);
  writeFileSync(join(root, "site", "page.html"), `${PAGE}\n__TYPO__`);
  assert.throws(() => run(root), /unresolved placeholder __TYPO__/);
});

test("the build fails on an empty document", (t) => {
  const root = fixture(t);
  writeFileSync(join(root, "site", "install.sh"), "");
  assert.throws(() => run(root), /INSTALL_SCRIPT is empty/);
});

test("the build checks the source file of a docs page", (t) => {
  const root = fixture(t);
  const docs = join(root, "site", "dist", "docs");
  writeFileSync(join(docs, "pages.json"), JSON.stringify([
    { id: "about", title: "Start", description: "Where to begin.",
      source: "src/content/docs/index.md", pageType: "plain" },
  ]));
  mkdirSync(join(docs, "about"));
  writeFileSync(join(docs, "about", "index.html"),
    '<title>Start</title><link rel="canonical" href="x"/>' +
    '<link rel="alternate" type="text/markdown" href="/docs/about.md"/>');
  writeFileSync(join(root, "site", "docs", "src", "content", "docs", "index.md"),
    "![](a.png)\n");
  assert.throws(() => run(root), /about: an image has no alt text/);
});

// The generated page list would hide an empty introduction.
test("the build fails on an empty llms introduction", (t) => {
  const root = fixture(t);
  writeFileSync(join(root, "site", "docs", "llms-intro.md"), "\n");
  assert.throws(() => run(root), /llms-intro\.md is empty/);
});

test("the build fails when the docs were not built", (t) => {
  const root = fixture(t);
  rmSync(join(root, "site", "dist"), { recursive: true });
  assert.throws(() => run(root), /build-docs\.sh/);
});

test("the worker serves the generated overview, reference and sitemap", (t) => {
  const worker = readFileSync(join(repo, "site", "worker.ts"), "utf8");
  assert.ok(worker.includes('"/llms.txt": LLMS_TXT,'));
  assert.ok(worker.includes('"/llms-full.txt": LLMS_FULL_TXT,'));
  const { out } = run(fixture(t));
  const built = evaluate(out);
  assert.ok(built.LLMS_TXT.startsWith("purple 1.2.3 "));
  assert.ok(built.LLMS_TXT.includes(
    "- [Start](https://getpurple.sh/docs/index.md): Where to begin.",
  ));
  assert.equal(built.LLMS_FULL_TXT, "# Start\n\n> Where to begin.\n\n" +
    "all of purple\n");
  assert.ok(built.SITEMAP.includes("<loc>https://getpurple.sh/docs/</loc>"));
});

test("the question markup says what the page shows", () => {
  const html = readFileSync(join(repo, "site", "page.html"), "utf8");
  const shown = [...html.matchAll(/<div class="qa"><h3>(.*?)<\/h3><p>(.*?)<\/p>/g)]
    .map((m) => [m[1], m[2]]);
  const blocks = [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)]
    .map((m) => JSON.parse(m[1]));
  const faq = blocks.find((block) => block["@type"] === "FAQPage");
  const marked = faq.mainEntity.map((q) => [q.name, q.acceptedAnswer.text]);
  assert.ok(shown.length > 0);
  assert.deepEqual(marked, shown);
});

test("the worker sends unknown docs paths to the docs 404 page", () => {
  const worker = readFileSync(join(repo, "site", "worker.ts"), "utf8");
  const docsBranch = worker.indexOf('url.pathname.startsWith("/docs/")');
  const plainNotFound = worker.indexOf('if (url.pathname !== "/")');
  assert.ok(docsBranch > 0, "the docs branch exists");
  assert.ok(docsBranch < plainNotFound, "it comes before the plain 404");
  assert.ok(worker.includes('"/docs/404.html"'));
  assert.ok(worker.includes("status: 404"));
});

test("the release version wins over Cargo.toml and is checked", (t) => {
  const root = fixture(t);
  const { result } = run(root, { PURPLE_RELEASE_VERSION: "9.8.7" });
  assert.equal(result.version, "9.8.7");
  assert.throws(() => run(root, { PURPLE_RELEASE_VERSION: "v9" }), /1\.2\.3/);
});
