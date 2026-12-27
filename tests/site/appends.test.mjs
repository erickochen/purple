// Guards of the list of docs changes that only add text.
import test from "node:test";
import assert from "node:assert/strict";
import { addedOnly, report } from "../../scripts/site/appends.mjs";

const PAGE = "site/docs/src/content/docs/hosts/host-list.mdx";
const file = (path, hunks) =>
    `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n${hunks}`;

test("lines added with nothing changed around them are listed", () => {
    const diff = file(PAGE, "@@ -40,0 +41,2 @@ ## Quick start\n+One more fact.\n+\n");
    assert.deepEqual(addedOnly(diff), [{ file: PAGE, line: 41, count: 1 }]);
    assert.match(report(addedOnly(diff))[0], /host-list\.mdx:41: 1 line/);
});

test("a rewrite is not listed", () => {
    const diff = file(PAGE, "@@ -40,2 +40,3 @@\n-Old.\n-Text.\n+New.\n+Text.\n+More.\n") +
        "@@ -50 +51 @@\n-Old line.\n+New line.\n";
    assert.deepEqual(addedOnly(diff), []);
});

test("a new section is not listed", () => {
    const diff = file(PAGE, "@@ -40,0 +41,3 @@\n+## Copy a host\n+\n+Press c.\n");
    assert.deepEqual(addedOnly(diff), []);
});

test("blank lines and imports are no text", () => {
    const diff = file(PAGE, "@@ -3,0 +4,2 @@\n+import { Steps } from 'x';\n+\n");
    assert.deepEqual(addedOnly(diff), []);
});

test("the generated CLI reference is left out", () => {
    const cli = "site/docs/src/content/docs/reference/cli.md";
    const diff = file(cli, "@@ -40,0 +41 @@\n+A new flag.\n") +
        file(PAGE, "@@ -9,0 +10 @@\n+A new fact.\n");
    assert.deepEqual(addedOnly(diff), [{ file: PAGE, line: 10, count: 1 }]);
});

test("each hunk of a file is judged alone", () => {
    const diff = file(PAGE, "@@ -5 +5 @@\n-Old.\n+New.\n@@ -40,0 +41 @@\n+Added.\n");
    assert.deepEqual(addedOnly(diff), [{ file: PAGE, line: 41, count: 1 }]);
});

test("an empty diff lists nothing", () => {
    assert.deepEqual(addedOnly(""), []);
});
