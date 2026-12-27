// Guards of the docs half of the site build.
import test from "node:test";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync } from "node:fs";
import { rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sharedValues } from "../../scripts/site/version.mjs";
import { placeholderPlugin } from "../../site/docs/src/placeholders.mjs";
import { assembleDocs, gitLastmod, PAGE_MARKER } from "../../scripts/site/docs.mjs";
import { SENTENCE_MAX_WORDS } from "../../scripts/site/prose.mjs";

function tempRoot(t) {
  const root = mkdtempSync(join(tmpdir(), "purple-docs-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return root;
}

test("shared values come from Cargo.toml and the build date", (t) => {
  const root = tempRoot(t);
  writeFileSync(join(root, "Cargo.toml"), 'version = "1.2.3"\n');
  const now = new Date("2026-12-26T10:00:00Z");
  const shared = sharedValues(root, {}, now);
  assert.equal(shared.version, "1.2.3");
  assert.deepEqual(shared.values, {
    __VERSION__: "1.2.3",
    __DATE_HUMAN__: "December 2026",
    __DATE__: "2026-12-26",
  });
});

// Markdown reads a bare `__VERSION__` in prose as bold text.
test("placeholders that parse as bold are filled, real bold is kept", () => {
  const source = "__VERSION__ **VERSION**";
  const plugin = placeholderPlugin({ __VERSION__: "1.2.3" });
  const strongAt = (start, end) => ({
    type: "strong",
    position: { start: { offset: start }, end: { offset: end } },
  });
  assert.deepEqual(plugin.strong(strongAt(0, 11), { source }), {
    type: "text",
    value: "1.2.3",
  });
  assert.equal(plugin.strong(strongAt(12, 23), { source }), undefined);
});

test("placeholders are filled in text and in code", () => {
  const tree = {
    type: "root",
    children: [
      { type: "text", value: "purple __VERSION__" },
      { type: "inlineCode", value: "v__VERSION__" },
      { type: "code", value: "PURPLE_VERSION=__VERSION__ sh" },
    ],
  };
  const plugin = placeholderPlugin({ __VERSION__: "1.2.3" });
  const context = {
    setField: (node, key, value) => {
      node[key] = value;
    },
  };
  for (const node of tree.children) {
    plugin[node.type](node, context);
  }
  assert.deepEqual(
    tree.children.map((node) => node.value),
    ["purple 1.2.3", "v1.2.3", "PURPLE_VERSION=1.2.3 sh"],
  );
});

const MARKDOWN_LINK = (id) =>
  `<link rel="alternate" type="text/markdown" href="/docs/${id}.md"/>`;
const HTML = (title, id) =>
  `<html><head><title>${title} - purple</title>` +
  `<link rel="canonical" href="x"/>${MARKDOWN_LINK(id)}</head>` +
  "<body></body></html>";

function docsFixture(t, { full, manifest } = {}) {
  const dist = tempRoot(t);
  const docs = join(dist, "docs");
  mkdirSync(join(docs, "hosts", "jump"), { recursive: true });
  const pages = manifest ?? [
    { id: "hosts/jump", title: "Jump", description: "Search it all.",
      source: "src/content/docs/hosts/jump.md", pageType: "plain" },
    { id: "index", title: "What is purple", description: "The start.",
      source: "src/content/docs/index.mdx", pageType: "splash" },
  ];
  writeFileSync(join(docs, "pages.json"), JSON.stringify(pages));
  writeFileSync(
    join(docs, "llms-full.txt"),
    full ?? [
      "<SYSTEM>full docs</SYSTEM>",
      "# What is purple\n\n> The start.\n\npurple manages hosts.",
      "# Jump\n\n> Search it all.\n\n1. Press `:`.",
    ].join(`\n\n${PAGE_MARKER}\n\n`),
  );
  writeFileSync(join(docs, "index.html"), HTML("What is purple", "index"));
  writeFileSync(join(docs, "hosts", "jump", "index.html"),
    HTML("Jump", "hosts/jump"));
  return dist;
}

// Without a `docsRoot` the source files of the pages are not read.
const assemble = (distDir, lastmodOf = () => "2026-12-01", docsRoot) =>
  assembleDocs({ distDir, intro: "# purple\n\n> A tool.", lastmodOf,
    today: "2026-12-26", docsRoot });

test("every page gets a markdown copy next to its HTML", (t) => {
  const dist = docsFixture(t);
  assemble(dist);
  const copy = readFileSync(join(dist, "docs", "hosts", "jump.md"), "utf8");
  assert.equal(copy, "# Jump\n\n> Search it all.\n\n1. Press `:`.\n");
  assert.ok(existsSync(join(dist, "docs", "index.md")));
});

test("llms.txt lists every page with its markdown copy", (t) => {
  const { llmsTxt } = assemble(docsFixture(t));
  assert.ok(llmsTxt.startsWith("# purple\n\n> A tool.\n\n## Docs\n\n"));
  assert.ok(llmsTxt.includes(
    "- [Jump](https://getpurple.sh/docs/hosts/jump.md): Search it all.",
  ));
  assert.ok(llmsTxt.includes("https://getpurple.sh/llms-full.txt"));
});

test("llms-full.txt holds every page and no marker", (t) => {
  const { llmsFullTxt } = assemble(docsFixture(t));
  assert.ok(llmsFullTxt.includes("# What is purple"));
  assert.ok(llmsFullTxt.includes("# Jump"));
  assert.ok(!llmsFullTxt.includes(PAGE_MARKER));
  assert.ok(!llmsFullTxt.includes("<SYSTEM>"));
});

test("the sitemap lists the landing page and every docs page", (t) => {
  const { sitemap } = assemble(docsFixture(t), (source) =>
    source.endsWith("jump.md") ? "2026-11-30" : null);
  assert.ok(sitemap.includes(
    "<url><loc>https://getpurple.sh/</loc><lastmod>2026-12-26</lastmod></url>",
  ));
  assert.ok(sitemap.includes(
    "<loc>https://getpurple.sh/docs/hosts/jump/</loc><lastmod>2026-11-30<",
  ));
  // A page git does not know yet gets the build date.
  assert.ok(sitemap.includes(
    "<loc>https://getpurple.sh/docs/</loc><lastmod>2026-12-26<",
  ));
});

test("the files only the build needs stay out of the upload", (t) => {
  const dist = docsFixture(t);
  assemble(dist);
  const ignored = readFileSync(join(dist, ".assetsignore"), "utf8").split("\n");
  for (const path of ["docs/pages.json", "docs/llms-full.txt",
    "docs/sitemap-index.xml"]) {
    assert.ok(ignored.includes(path), path);
  }
});

test("running twice gives the same result", (t) => {
  const dist = docsFixture(t);
  assert.deepEqual(assemble(dist), assemble(dist));
});

test("the build fails when the docs were not built", (t) => {
  assert.throws(() => assemble(tempRoot(t)), /build-docs\.sh/);
});

test("the build fails on a page without a pageType", (t) => {
  const manifest = [
    { id: "hosts/jump", title: "Jump", description: "Search it all.",
      source: "src/content/docs/hosts/jump.md" },
  ];
  assert.throws(
    () => assemble(docsFixture(t, { manifest })),
    /docs page hosts\/jump has no pageType/,
  );
});

test("the build fails on two pages with one title", (t) => {
  const full = ["# Jump\n\na", "# Jump\n\nb"].join(`\n\n${PAGE_MARKER}\n\n`);
  assert.throws(() => assemble(docsFixture(t, { full })), /share the title/);
});

test("the build fails on a page without content in llms-full.txt", (t) => {
  const full = "# Jump\n\n> Search it all.\n\nbody";
  assert.throws(() => assemble(docsFixture(t, { full })), /What is purple/);
});

test("the build fails on a component tag in a markdown copy", (t) => {
  const full = ["# What is purple\n\nx", "# Jump\n\n<Steps>1. a</Steps>"]
    .join(`\n\n${PAGE_MARKER}\n\n`);
  assert.throws(() => assemble(docsFixture(t, { full })), /component tag/);
});

test("the build fails on a leftover placeholder in a page", (t) => {
  const dist = docsFixture(t);
  writeFileSync(join(dist, "docs", "index.html"),
    HTML("What is purple", "index") + "__VERSION__");
  assert.throws(() => assemble(dist), /unresolved placeholder __VERSION__/);
});

test("the build fails on a page without a canonical link", (t) => {
  const dist = docsFixture(t);
  writeFileSync(join(dist, "docs", "index.html"), "<title>x</title>");
  assert.throws(() => assemble(dist), /canonical/);
});

test("the build fails on a page that does not link its markdown copy", (t) => {
  const canonical = '<link rel="canonical" href="x"/>';
  const wrong = [
    canonical,
    canonical + MARKDOWN_LINK("hosts/jump"),
    // A link in the text is not the link in the head.
    `${canonical}<a href="/docs/index.md">copy</a>`,
  ];
  for (const html of wrong) {
    const dist = docsFixture(t);
    writeFileSync(join(dist, "docs", "index.html"), html);
    assert.throws(
      () => assemble(dist),
      /"index" does not link its markdown copy \/docs\/index\.md/,
    );
  }
});

test("gitLastmod gives the commit date, or null when git has none", (t) => {
  const repo = tempRoot(t);
  // A bare environment keeps the fixture clear of the config and repository
  // of the caller.
  const env = {
    PATH: process.env.PATH,
    HOME: repo,
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_AUTHOR_DATE: "2026-03-04T12:00:00+00:00",
    GIT_COMMITTER_DATE: "2026-03-04T12:00:00+00:00",
  };
  const git = (...args) =>
    execFileSync("git", args, { cwd: repo, env, stdio: "pipe" });
  writeFileSync(join(repo, "committed.md"), "one");
  writeFileSync(join(repo, "draft.md"), "two");
  git("init", "--quiet");
  git("add", "committed.md");
  git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.com",
    "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "test: fixture");
  const lastmodOf = gitLastmod(repo);
  assert.equal(lastmodOf("committed.md"), "2026-03-04");
  assert.equal(lastmodOf("draft.md"), null);
  assert.equal(gitLastmod(tempRoot(t))("committed.md"), null);
});

test("the build fails on a leftover placeholder in a markdown copy", (t) => {
  const full = ["# What is purple\n\nx", "# Jump\n\nv__VERSION__"]
    .join(`\n\n${PAGE_MARKER}\n\n`);
  assert.throws(
    () => assemble(docsFixture(t, { full })),
    /unresolved placeholder __VERSION__ in docs page "hosts\/jump"/,
  );
});

test("the build fails on a page without HTML", (t) => {
  const dist = docsFixture(t);
  rmSync(join(dist, "docs", "index.html"));
  assert.throws(() => assemble(dist), /"index" has no HTML/);
});

test("the build fails on a later part without a heading", (t) => {
  const full = ["# What is purple\n\nx", "# Jump\n\nbefore", "after"]
    .join(`\n\n${PAGE_MARKER}\n\n`);
  assert.throws(
    () => assemble(docsFixture(t, { full })),
    /part 3 of llms-full\.txt does not start with a page heading/,
  );
});

test("the build fails on a part that is not in the manifest", (t) => {
  const full = ["# What is purple\n\nx", "# Jump\n\ny", "# Stray\n\nz"]
    .join(`\n\n${PAGE_MARKER}\n\n`);
  assert.throws(
    () => assemble(docsFixture(t, { full })),
    /"Stray" is in llms-full\.txt but not in pages\.json/,
  );
});

const LONG_SENTENCE = `${"word ".repeat(SENTENCE_MAX_WORDS)}word.`;
const fullDocs = (start, jump) =>
  [`# What is purple\n\n${start}`, `# Jump\n\n${jump}`]
    .join(`\n\n${PAGE_MARKER}\n\n`);

// A docs project holding the source file of the one page that is checked.
function sourceFixture(t, text) {
  const root = tempRoot(t);
  const dir = join(root, "src", "content", "docs", "hosts");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "..", "index.mdx"), "The start.\n");
  if (text !== undefined) writeFileSync(join(dir, "jump.md"), text);
  return root;
}

test("the build fails on a sentence that is too long", (t) => {
  const full = fullDocs("x", LONG_SENTENCE);
  assert.throws(
    () => assemble(docsFixture(t, { full })),
    /hosts\/jump: sentence has 21 words/,
  );
});

// The markdown copy of a page whose rendered text is `jump`.
function copyOf(t, jump) {
  const dist = docsFixture(t, { full: fullDocs("x", jump) });
  const { llmsFullTxt } = assemble(dist);
  const copy = readFileSync(join(dist, "docs", "hosts", "jump.md"), "utf8");
  assert.ok(llmsFullTxt.includes(copy.trim()));
  return copy;
}

test("a link card in a copy keeps its title apart from its description", (t) => {
  const cards = "[Start](/docs/start/)See it.\n\n[i3D.net [EU]](/docs/i3d/)3 steps.";
  assert.equal(
    copyOf(t, cards),
    "# Jump\n\n[Start](/docs/start/): See it.\n\n[i3D.net [EU]](/docs/i3d/): 3 steps.\n",
  );
});

test("a link in the text of a copy stays as it is", (t) => {
  for (const text of [
    "[Start](/docs/start/).", "[Start](/docs/start/) now.", "[Tag](/docs/t/)s.",
    "See [Start](/docs/start/)Now.", "```md\n[Start](/docs/start/)See it.\n```",
  ]) {
    assert.equal(copyOf(t, text), `# Jump\n\n${text}\n`);
  }
});

test("a home folder path in a copy has no backslash", (t) => {
  assert.equal(
    copyOf(t, "\\~/.ssh/config\n\n## Keys in \\~/.ssh/ now\n\n   \\~/.zshrc"),
    "# Jump\n\n~/.ssh/config\n\n## Keys in ~/.ssh/ now\n\n   ~/.zshrc\n",
  );
});

test("an escaped tilde that markdown or code needs stays", (t) => {
  for (const text of [
    "A \\~word\\~ here.", "It is `a \\~/b` there.", "It is `a\n\\~/b` there.",
    "```sh\necho \\~/a\n```",
  ]) {
    assert.equal(copyOf(t, text), `# Jump\n\n${text}\n`);
  }
});

test("the generated CLI reference is not checked", (t) => {
  const manifest = [
    { id: "reference/cli", title: "CLI", description: "Every command.",
      source: "src/content/docs/reference/cli.md", pageType: "reference" },
  ];
  const dist = docsFixture(t, { manifest, full: `# CLI\n\n${LONG_SENTENCE}` });
  mkdirSync(join(dist, "docs", "reference", "cli"), { recursive: true });
  writeFileSync(join(dist, "docs", "reference", "cli", "index.html"),
    HTML("CLI", "reference/cli"));
  assert.doesNotThrow(() => assemble(dist, undefined, tempRoot(t)));
});

test("the build lists every problem on its own line", (t) => {
  const full = fullDocs("x", `${LONG_SENTENCE}\n\nJust press it.`);
  const root = sourceFixture(t, "![](a.png)\n");
  assert.throws(
    () => assemble(docsFixture(t, { full }), undefined, root),
    (error) => {
      const lines = error.message.split("\n").slice(1);
      assert.equal(lines.length, 3);
      assert.match(lines[0], /^hosts\/jump: sentence has 21 words/);
      assert.match(lines[1], /^hosts\/jump: found "just", leave it out$/);
      assert.match(lines[2], /^hosts\/jump: an image has no alt text$/);
      return true;
    },
  );
});

test("the build fails when a source file cannot be read", (t) => {
  assert.throws(
    () => assemble(docsFixture(t), undefined, sourceFixture(t)),
    /docs page "hosts\/jump" has no readable source/,
  );
});

test("source files are only read with a docs root", (t) => {
  assert.doesNotThrow(() => assemble(docsFixture(t)));
});

const FEATURE_TEXT = "![The list](a.png)\n\n## Quick start\n\n1. Go\n\n" +
  "## Shortcuts\n\n| <kbd>z</kbd> | Do |\n\n" +
  "<details>\n<summary>How it works</summary>\n\nIt runs.\n\n</details>\n\n" +
  "## If something goes wrong\n\nLook.\n";

// One feature page, with or without the page that lists every shortcut.
function shortcutFixture(t, reference) {
  const pages = [
    { id: "hosts/x", title: "X", description: "One.", pageType: "feature",
      source: "src/content/docs/hosts/x.md", text: FEATURE_TEXT },
  ];
  if (reference !== undefined) {
    pages.push({ id: "reference/keyboard-shortcuts", title: "All",
      description: "Every one.", pageType: "reference",
      source: "src/content/docs/reference/keyboard-shortcuts.md",
      text: reference });
  }
  const full = pages.map((p) => `# ${p.title}\n\n${p.text}`)
    .join(`\n\n${PAGE_MARKER}\n\n`);
  const dist = docsFixture(t, { full, manifest: pages });
  const root = tempRoot(t);
  for (const { id, title, source, text } of pages) {
    mkdirSync(join(dist, "docs", id), { recursive: true });
    writeFileSync(join(dist, "docs", id, "index.html"), HTML(title, id));
    mkdirSync(join(root, source, ".."), { recursive: true });
    writeFileSync(join(root, source), text);
  }
  return () => assemble(dist, undefined, root);
}

test("the build compares feature shortcuts with the reference", (t) => {
  assert.doesNotThrow(shortcutFixture(t, "| <kbd>z</kbd> | Do |\n"));
  assert.throws(
    shortcutFixture(t, "| <kbd>j</kbd> | Do |\n"),
    /hosts\/x: the shortcut "z" is not on reference\/keyboard-shortcuts/,
  );
});

test("the build compares the shortcuts on every page", (t) => {
  const root = sourceFixture(t, "Press <kbd>z</kbd>.\n");
  assert.throws(
    () => assemble(docsFixture(t), undefined, root),
    /there is no page reference\/keyboard-shortcuts/,
  );
});

test("the build fails on a feature page without the reference", (t) => {
  assert.throws(
    shortcutFixture(t),
    /there is no page reference\/keyboard-shortcuts/,
  );
});
