// Guards of the mapping from changed files to the URLs that are reported.
import test from "node:test";
import assert from "node:assert/strict";
import { changedUrls } from "../../scripts/site/indexnow.mjs";

test("a changed page maps to its URL", () => {
  assert.deepEqual(
    changedUrls([
      "site/docs/src/content/docs/hosts/jump.md",
      "site/docs/src/content/docs/index.mdx",
    ]),
    ["https://getpurple.sh/docs/hosts/jump/", "https://getpurple.sh/docs/"],
  );
});

test("the landing page sources map to the root", () => {
  assert.deepEqual(changedUrls(["site/page.html", "site/demo.js"]),
    ["https://getpurple.sh/"]);
});

test("other files map to nothing", () => {
  assert.deepEqual(changedUrls(["src/main.rs", "site/docs/package.json"]), []);
});

test("no files means the landing page alone", () => {
  assert.deepEqual(changedUrls([]), ["https://getpurple.sh/"]);
});
