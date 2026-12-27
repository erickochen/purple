// Guards that a message the docs quote is a message purple has.
import test from "node:test";
import assert from "node:assert/strict";
import {
    checkQuotes,
    isQuoted,
    quoteProblems,
    quotes,
    sourceTexts,
} from "../../scripts/site/quotes.mjs";

const CODE = [
    'pub const TUNNEL_REMOVED: &str = "Tunnel removed from the list.";',
    "pub fn host_gone(alias: &str) -> String {",
    '    format!("Host not found: {alias}. Call list_hosts to see every host.")',
    "}",
    'pub const SHORT: &str = "{}: {}";',
    'pub const CONFIG_PATH: &str = "~/.ssh/config";',
    'pub fn skipped(label: &str) -> String { format!("{label} is not on this machine. Skipped.") }',
    "#[cfg(test)]",
    "mod path_tests {",
    '    const IN_ANOTHER_TEST_MODULE: &str = "This text is in a second test module.";',
    "}",
    'pub const AFTER_A_TEST_MODULE: &str = "This text follows a test module.";',
    "#[cfg(test)]",
    "mod tests {",
    '    const ONLY_IN_A_TEST: &str = "This text is only in a test.";',
    "}",
].join("\n");
const TEXTS = sourceTexts(CODE);

test("texts come from the code and not from its test module", () => {
    const all = TEXTS.map(({ text }) => text);
    assert.ok(all.includes("Tunnel removed from the list."));
    assert.ok(!all.includes("This text is only in a test."));
    assert.ok(!all.includes("This text is in a second test module."));
    assert.ok(all.includes("This text follows a test module."));
});

test("a text with too few fixed characters is left out", () => {
    assert.ok(!TEXTS.some(({ text }) => text === "{}: {}"));
});

test("only a code span that reads as a sentence is a quote", () => {
    const page = [
        "purple shows `Tunnel removed from the list.` and `purple sync --all`.",
        "Set `Read only` or press `Enter`. It says `Run it?` too.",
        "```text",
        "`A sentence in a block.`",
        "```",
    ].join("\n");
    assert.deepEqual(quotes(page), ["Tunnel removed from the list."]);
    assert.deepEqual(quotes("It says `purple did not run this.` then."), [
        "purple did not run this.",
    ]);
});

test("a quote that is in the code passes", () => {
    assert.ok(isQuoted("Tunnel removed from the list.", TEXTS));
});

test("a quote may fill a placeholder with an example", () => {
    assert.ok(isQuoted("Host not found: web-1. Call list_hosts to see every host.", TEXTS));
});

test("a quote may stop before the end of the message", () => {
    assert.ok(isQuoted("Host not found: <name>.", TEXTS));
    assert.ok(isQuoted("Tunnel removed from the list", TEXTS));
});

test("a quote may open with the value of a first placeholder", () => {
    assert.ok(isQuoted("Cursor is not on this machine. Skipped.", TEXTS));
    assert.ok(!isQuoted("Cursor is not on this computer. Skipped.", TEXTS));
});

test("a sentence that only holds a short text of the code fails", () => {
    assert.ok(!isQuoted("purple deleted every host in ~/.ssh/config without asking.", TEXTS));
    assert.ok(!isQuoted("The tunnel was removed from the list. All of them.", TEXTS));
    assert.ok(!isQuoted("Host not found: web-1. Call nobody about it.", TEXTS));
});

test("a reworded message fails", () => {
    assert.ok(!isQuoted("Tunnel deleted from the list.", TEXTS));
    assert.ok(!isQuoted("Host was not found: web-1.", TEXTS));
});

test("a problem names the page and the quote", () => {
    const pages = [{ id: "tunnels.mdx", markdown: "purple shows `Tunnel is gone now.`" }];
    assert.deepEqual(quoteProblems(pages, TEXTS), [
        'tunnels.mdx: purple has no message "Tunnel is gone now."',
    ]);
    assert.deepEqual(quoteProblems(pages, TEXTS, ["Tunnel is gone now."]), []);
});

test("every message the docs of this repository quote is in the code", () => {
    assert.deepEqual(checkQuotes(), []);
});
