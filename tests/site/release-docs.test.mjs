// Guards that the docs cover the newest release.
import test from "node:test";
import assert from "node:assert/strict";
import {
    checkRelease,
    isDocsPage,
    newestRelease,
    releaseProblems,
} from "../../scripts/site/release-docs.mjs";

const CHANGELOG = [
    "## 9.1.0 - 2030-01-02",
    "",
    "- feat: Tunnels start when purple starts.",
    "- change: The host list sorts faster.",
    "- fix: A crash on an empty config.",
    "- Thanks to @someone for the report",
    "",
    "## 9.0.0 - 2030-01-01",
    "",
    "- feat: An older feature.",
].join("\n");
const anyPage = () => true;

test("only the feat and change lines of the first section count", () => {
    assert.deepEqual(newestRelease(CHANGELOG), {
        version: "9.1.0",
        lines: ["Tunnels start when purple starts.", "The host list sorts faster."],
    });
});

test("a line with a page or a reason passes", () => {
    const map = {
        "9.1.0": {
            "Tunnels start when purple starts.": "tunnels",
            "The host list sorts faster.": "none: no page describes speed",
        },
    };
    assert.deepEqual(releaseProblems(CHANGELOG, map, anyPage), []);
});

test("a line without an entry fails", () => {
    const map = { "9.1.0": { "Tunnels start when purple starts.": "tunnels" } };
    const problems = releaseProblems(CHANGELOG, map, anyPage);
    assert.equal(problems.length, 1);
    assert.match(problems[0], /The host list sorts faster\./);
});

test("an entry of an older release does not count", () => {
    const map = { "9.0.0": { "Tunnels start when purple starts.": "tunnels" } };
    assert.equal(releaseProblems(CHANGELOG, map, anyPage).length, 2);
});

test("a page that does not exist fails", () => {
    const map = {
        "9.1.0": {
            "Tunnels start when purple starts.": "tunels",
            "The host list sorts faster.": "none: no page describes speed",
        },
    };
    const problems = releaseProblems(CHANGELOG, map, (page) => page === "tunnels");
    assert.equal(problems.length, 1);
    assert.match(problems[0], /tunels/);
});

test("none needs a reason", () => {
    const map = {
        "9.1.0": {
            "Tunnels start when purple starts.": "none:",
            "The host list sorts faster.": "none: no page describes speed",
        },
    };
    assert.equal(releaseProblems(CHANGELOG, map, () => false).length, 1);
});

test("a changelog without a release fails", () => {
    assert.equal(releaseProblems("# Changes\n", {}, anyPage).length, 1);
});

test("a page is found as a file or as the index of a folder", () => {
    assert.ok(isDocsPage("tunnels"));
    assert.ok(isDocsPage("providers"));
    assert.ok(isDocsPage("reference/keyboard-shortcuts"));
    assert.ok(!isDocsPage("no-such-page"));
    assert.ok(!isDocsPage("../../../../README"));
    assert.ok(!isDocsPage("/"));
});

test("the docs cover the newest release of this repository", () => {
    assert.deepEqual(checkRelease(), []);
});
