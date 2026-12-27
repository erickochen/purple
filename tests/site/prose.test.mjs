// Guards of the writing rules for the docs pages.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
    SENTENCE_MAX_WORDS, sentences, checkPage, checkShortcuts, checkSource, outsideFences,
} from "../../scripts/site/prose.mjs";

const WORDS = [
    { use: "host", not: ["machine"] },
    { use: "server", not: ["droplet"], except: ["providers/digitalocean"] },
];
const page = (pageType, id = "hosts/x") => ({ id, pageType });
const long = Array.from({ length: SENTENCE_MAX_WORDS + 1 }, () => "word").join(" ");

test("sentences skips code, tables and headings", () => {
    const md = "# Title here\n\nOne. Two words.\n\n```\ncode. here.\n```\n\n| a. | b |\n";
    assert.deepEqual(sentences(md), ["One.", "Two words."]);
});

test("a list item is its own sentence", () => {
    assert.deepEqual(sentences("1. Press a\n2. Type the name\n"), [
        "Press a", "Type the name",
    ]);
    assert.deepEqual(sentences("1) Press a\n2) Type the name\n"), [
        "Press a", "Type the name",
    ]);
});

test("a code block in a list item or with a language is skipped", () => {
    const md = "* Run it\n\n  ```bash\n  # a. machine\n  ```\n\n" +
        "````md\n```\nmachine\n```\n````\n\nDone.\n";
    assert.deepEqual(sentences(md), ["Run it", "Done."]);
    assert.deepEqual(checkPage(page("plain"), md, WORDS), []);
});

test("a sentence may start in lower case", () => {
    assert.deepEqual(sentences("It runs. purple stops. ssh exits."), [
        "It runs.", "purple stops.", "ssh exits.",
    ]);
});

test("an abbreviation does not end a sentence", () => {
    const md = "Use a tag, e.g. prod, i.e. live vs. test.";
    assert.deepEqual(sentences(md), [md]);
});

test("a closing quote stays with its sentence", () => {
    assert.deepEqual(sentences("It says “done.” Then it stops."), [
        "It says “done.”", "Then it stops.",
    ]);
});

test("a quoted paragraph break ends a sentence", () => {
    assert.deepEqual(sentences("> One\n>\n> Two\n"), ["One", "Two"]);
});

test("inline code counts as one word", () => {
    const md = `${long.split(" ").slice(2).join(" ")} \`a b c d e\`.`;
    assert.deepEqual(checkPage(page("plain"), md, []), []);
});

test("a sentence over the limit is reported with its page", () => {
    const problems = checkPage(page("plain"), `${long}.`, []);
    assert.equal(problems.length, 1);
    assert.match(problems[0], /hosts\/x/);
    assert.match(problems[0], /21 words/);
});

test("a listed word is reported outside code only", () => {
    const md = "Pick a machine.\n\n`machine` is fine.\n";
    const problems = checkPage(page("plain"), md, WORDS);
    assert.equal(problems.length, 1);
    assert.match(problems[0], /"machine".*use "host"/);
});

test("a listed word with an underscore is found", () => {
    const words = [{ use: "SSH config", not: ["ssh_config"] }];
    for (const md of ["Edit ssh_config now.", "Edit _ssh\\_config_ now."]) {
        assert.match(checkPage(page("plain"), md, words)[0], /"ssh_config"/);
    }
});

function providerPage(extra = "C.") {
    return [
        "Lead.", "## Before you start", "A.", "## Add the provider", "1. Do",
        "## What you get", "B.", "## Good to know", extra,
    ].join("\n\n");
}

test("an excepted page may use the word", () => {
    const md = providerPage("A droplet is a server.");
    const digitalocean = page("provider", "providers/digitalocean");
    assert.deepEqual(checkPage(digitalocean, md, WORDS), []);
    assert.equal(checkPage(page("provider"), md, WORDS).length, 1);
});

const FEATURE = [
    "Lead.", "## Quick start", "1. Do", "## Add a tunnel", "Text.",
    "## Shortcuts", "| a | b |", "## If something goes wrong", "See.",
].join("\n\n");

test("a feature page with the headings in order passes", () => {
    assert.deepEqual(checkPage(page("feature"), FEATURE, []), []);
});

test("a feature page without Quick start first fails", () => {
    const md = FEATURE.replace("## Quick start", "## Start");
    assert.match(checkPage(page("feature"), md, [])[0], /Quick start/);
});

test("a feature page must end with If something goes wrong", () => {
    const md = `${FEATURE}\n\n## Limits\n\nText.`;
    assert.match(checkPage(page("feature"), md, [])[0], /If something goes wrong/);
});

test("a provider page needs its four headings in order", () => {
    assert.deepEqual(checkPage(page("provider"), providerPage(), []), []);
    const md = providerPage().replace("## What you get", "## Result");
    assert.match(checkPage(page("provider"), md, [])[0], /What you get/);
});

test("every provider heading needs text below it", () => {
    for (const [text, name] of [
        ["A.", "Before you start"], ["1. Do", "Add the provider"],
        ["B.", "What you get"], ["C.", "Good to know"],
    ]) {
        for (const empty of ["", "### Limits"]) {
            const md = providerPage().replace(`\n\n${text}`, `\n\n${empty}`);
            assert.deepEqual(checkPage(page("provider"), md, []), [
                `hosts/x: "${name}" has no text`,
            ]);
        }
    }
    const code = providerPage("```sh\nls\n```");
    assert.deepEqual(checkPage(page("provider"), code, []), []);
});

test("Shortcuts is the second to last heading of a feature page", () => {
    const md = FEATURE.replace("## Add a tunnel\n\nText.\n\n", "")
        .replace("## If something", "## Add a tunnel\n\nText.\n\n## If something");
    assert.deepEqual(checkPage(page("feature"), md, []), [
        'hosts/x: "Shortcuts" must be the second to last heading',
    ]);
});

test("a feature page has each heading once", () => {
    for (const name of ["Quick start", "Add a tunnel"]) {
        const md = FEATURE.replace("## Shortcuts", `## ${name}\n\nA.\n\n## Shortcuts`);
        assert.deepEqual(checkPage(page("feature"), md, []), [
            `hosts/x: the heading "${name}" is there more than once`,
        ]);
    }
});

test("a troubleshooting problem needs its three parts in order", () => {
    const good = "## Connection refused\n\n**What you see**\n\nA.\n\n**Why**\n\nB."
        + "\n\n**What to do**\n\n1. C";
    assert.deepEqual(checkPage(page("troubleshooting"), good, []), []);
    const bad = good.replace("**Why**\n\nB.\n\n", "");
    assert.match(
        checkPage(page("troubleshooting"), bad, [])[0],
        /Connection refused.*Why/,
    );
});

// The markdown copy of details, asides, marked code, tabs and images.
const COMPONENTS = [
    "# Title",
    "> What this page is about.",
    "How it works",
    "purple reads the file.",
    "Caution",
    "This changes your SSH config.",
    "\\~/.ssh/config",
    "```diff\n Host web\n-  User a\n+  User b\n```",
    "* macOS\n\n  Run the installer.\n\n  ```bash\n  brew install purple\n  ```",
    "* Linux\n\n  Run the script.",
    "![The host list](/docs/_astro/list.1a2b.webp)",
].join("\n\n");

test("the markdown of components passes", () => {
    assert.deepEqual(checkPage(page("plain"), COMPONENTS, WORDS), []);
});

test("an image without alt text fails", () => {
    assert.match(checkSource("hosts/x", "plain", "![](a.png)")[0], /alt text/);
    assert.deepEqual(checkSource("hosts/x", "plain", "![The list](a.png)"), []);
});

test("an image in code needs no alt text", () => {
    const src = "Write `![](a.png)`.\n\n```md\n![](a.png)\n```\n";
    assert.deepEqual(checkSource("hosts/x", "plain", src), []);
});

test("a feature page needs an image above Quick start", () => {
    const src = "Lead.\n\n## Quick start\n\n![The list](a.png)\n";
    assert.match(checkSource("hosts/x", "feature", src)[0], /above Quick start/);
});

const HOW_IT_WORKS = "\n<details>\n<summary>How it works</summary>\n\nA.\n\n</details>\n";

test("a Sign-in feature page needs no image", () => {
    const src = `Lead.\n\n## Quick start\n${HOW_IT_WORKS}`;
    assert.deepEqual(checkSource("sign-in/passwords", "feature", src), []);
});

test("a feature page needs a How it works block", () => {
    const src = "Lead.\n\n## Quick start\n";
    const missing = ['sign-in/x: missing the "How it works" block'];
    assert.deepEqual(checkSource("sign-in/x", "feature", src), missing);
    const inCode = `${src}\n\`\`\`html${HOW_IT_WORKS}\`\`\`\n`;
    assert.deepEqual(checkSource("sign-in/x", "feature", inCode), missing);
    assert.deepEqual(checkSource("sign-in/x", "plain", src), []);
});

test("a code block that is not closed is reported", () => {
    const missing = ["hosts/x: a code block is not closed"];
    for (const src of ["A.\n\n```sh\nls\n", "````md\n```\n", "1. ~~~\n   ls\n"]) {
        assert.deepEqual(checkSource("hosts/x", "plain", src), missing, src);
    }
    assert.deepEqual(checkSource("hosts/x", "plain", "```sh\nls\n```\n\nA.\n"), []);
});

test("a change outside code blocks leaves the blocks alone", () => {
    const md = "a\n\n```\na\n```\n\na\na";
    assert.equal(
        outsideFences(md, (text) => text.replaceAll("a", "b")),
        "b\n\n```\na\n```\n\nb\nb",
    );
});

const found = (md, words = LIST) => checkPage(page("plain"), md, words);
const LIST = JSON.parse(readFileSync(
    new URL("../../site/docs/wordlist.json", import.meta.url), "utf8"));
const words = (count) => `${Array(count).fill("word").join(" ")}.`;

test("a sentence may have the limit and no more", () => {
    assert.equal(SENTENCE_MAX_WORDS, 20);
    assert.deepEqual(found(words(20)), []);
    assert.match(found(words(21))[0], /21 words/);
});

test("prose after a fence that opens on a list line is checked", () => {
    for (const marker of ["1.", "-", "*", "+", ">"]) {
        const indent = marker === ">" ? "> " : "   ";
        const md = `${marker} \`\`\`sh\n${indent}ls\n${indent}\`\`\`\n\n` +
            `${words(30)}\n\nPick a machine.\n\n\`\`\`sh\nx\n\`\`\``;
        const problems = found(md);
        assert.equal(problems.length, 2, marker);
        assert.match(problems[0], /30 words/);
        assert.match(problems[1], /"machine"/);
    }
});

test("headings after a fence on a list line are seen", () => {
    const md = FEATURE.replace("1. Do", "1. ```sh\n   ls\n   ```") +
        "\n\n```sh\nx\n```";
    assert.deepEqual(checkPage(page("feature"), md, []), []);
});

test("a fence in a blockquote is skipped", () => {
    assert.deepEqual(sentences("> ```sh\n> a. machine\n> ```\n\nDone."), ["Done."]);
});

test("a plural of a listed word is reported", () => {
    for (const word of ["machines", "vendors", "dialogs", "config files"]) {
        assert.equal(found(`Two ${word} here.`).length, 1, word);
    }
});

test("a listed word is matched in any case", () => {
    assert.match(found("Modal.")[0], /"modal"/);
});

test("a hyphenated compound is one word", () => {
    const md = "A box-drawing, just-in-time and easy-to-read search box.";
    assert.deepEqual(found(md), []);
});

test("a code span keeps the words around it apart", () => {
    assert.deepEqual(found("Edit the config `x` file."), []);
});

test("a URL is not checked for words", () => {
    for (const url of ["https://x.io/machine", "<https://x.io/machine>"]) {
        assert.deepEqual(found(`See ${url} now.`), [], url);
    }
});

test("more abbreviations stay inside their sentence", () => {
    for (const md of [
        "Tags, etc. are kept.", "See cf. Tags for more.",
        "It takes approx. 5 MB.", "Use key no. 2 here.",
    ]) {
        assert.deepEqual(sentences(md), [md]);
    }
    assert.deepEqual(sentences("Tags, hosts, etc. Then stop."), [
        "Tags, hosts, etc.", "Then stop.",
    ]);
    assert.deepEqual(sentences("The answer is no. Stop."), [
        "The answer is no.", "Stop.",
    ]);
});

test("an image tag or component needs alt text", () => {
    for (const src of [
        '<img src="a.png">', '<img src="a.png" alt="">',
        "<Image src={list} />", '<Image src={list} alt={""} />',
    ]) {
        assert.match(checkSource("hosts/x", "plain", src)[0], /alt text/, src);
    }
    for (const src of [
        '<img src="a.png" alt="The list">', "<Image src={list} alt={title} />",
        '<Image\n  src={list}\n  alt="Press `:`"\n/>', '<img alt="`:`">',
    ]) {
        assert.deepEqual(checkSource("hosts/x", "plain", src), [], src);
    }
});

test("an alt text may hold brackets", () => {
    const src = `![A [bracket] alt](a.png)\n\n## Quick start\n${HOW_IT_WORKS}`;
    assert.deepEqual(checkSource("hosts/x", "feature", src), []);
    assert.deepEqual(found("![A [machine] alt](a.png)"), []);
});

test("a feature page needs a Shortcuts heading", () => {
    const md = FEATURE.replace("## Shortcuts", "## Keys");
    assert.match(checkPage(page("feature"), md, [])[0], /Shortcuts/);
});

const problem = (title, parts) =>
    [`## ${title}`, ...parts.flatMap((part) => [`**${part}**`, "A."])].join("\n\n");
const PARTS = ["What you see", "Why", "What to do"];
const troubleshooting = (md) => checkPage(page("troubleshooting"), md, []);

test("troubleshooting parts in reversed order fail", () => {
    const md = problem("Refused", [...PARTS].reverse());
    assert.match(troubleshooting(md)[0], /Refused/);
});

test("a later troubleshooting problem is checked too", () => {
    const md = `${problem("First", PARTS)}\n\n${problem("Second", ["Why"])}`;
    const problems = troubleshooting(md);
    assert.equal(problems.length, 1);
    assert.match(problems[0], /Second.*What you see/);
});

test("every troubleshooting part needs text", () => {
    for (const part of PARTS) {
        for (const empty of ["", "### Limits"]) {
            const md = problem("Refused", PARTS)
                .replace(`**${part}**\n\nA.`, `**${part}**\n\n${empty}`);
            assert.deepEqual(troubleshooting(md), [
                `hosts/x: "Refused" has no text under "${part}"`,
            ]);
        }
    }
    const code = problem("Refused", PARTS).replace("A.", "```text\nrefused\n```");
    assert.deepEqual(troubleshooting(code), []);
});

test("a part named inside a line does not count", () => {
    const md = problem("Refused", PARTS).replace("**Why**", "Read **Why** here.");
    assert.match(troubleshooting(md)[0], /"Why"/);
});

test("a troubleshooting page needs a problem heading", () => {
    assert.deepEqual(troubleshooting("Lead."), [
        "hosts/x: a troubleshooting page needs at least one problem heading",
    ]);
});

test("a fence closes on a line with a carriage return", () => {
    assert.deepEqual(sentences("```\r\nls\r\n```\r\nDone.\r\n"), ["Done."]);
});

const REFERENCE = "| <kbd>j</kbd> or <kbd>↓</kbd> | Go down |\n" +
    "| <kbd>g</kbd> and <kbd>G</kbd> | Go to the top or bottom |\n" +
    "| <kbd>Ctrl-K</kbd> | Restart |\n| <kbd>/</kbd> | Search |\n" +
    "| <kbd>Shift+Tab</kbd> | Go back |\n";
const shortcuts = (rows, before = "", after = "") =>
    checkShortcuts(
        "hosts/x", "feature",
        `${before}\n\n## Shortcuts\n\n${rows}\n\n${after}`, REFERENCE,
    );

test("a shortcut that the reference lists passes", () => {
    const rows = "| <kbd>j</kbd> or <kbd>↓</kbd> | Down |\n| <kbd>/</kbd> | Find |";
    assert.deepEqual(shortcuts(rows), []);
});

test("a shortcut that the reference lacks is reported once", () => {
    const rows = "| <kbd>z</kbd> | Do |\n| <kbd>z</kbd> | Do more |";
    assert.deepEqual(shortcuts(rows), [
        "hosts/x: the shortcut \"z\" is not on reference/keyboard-shortcuts",
    ]);
});

test("upper and lower case are two shortcuts", () => {
    assert.match(shortcuts("<kbd>J</kbd>")[0], /"J"/);
    assert.match(shortcuts("<kbd>Shift+tab</kbd>")[0], /"Shift\+tab"/);
});

test("a combination may have a plus or a hyphen", () => {
    assert.deepEqual(shortcuts("<kbd>Ctrl+K</kbd> <kbd>Shift-Tab</kbd>"), []);
    assert.match(shortcuts("<kbd>Ctrl+J</kbd>")[0], /"Ctrl\+J"/);
});

test("each side of a pair in one label is checked", () => {
    assert.deepEqual(shortcuts("<kbd>g/G</kbd>"), []);
    assert.match(shortcuts("<kbd>j/k</kbd>")[0], /"k"/);
});

test("a shortcut anywhere on the page is compared", () => {
    const unknown = ['hosts/x: the shortcut "z" is not on reference/keyboard-shortcuts'];
    const step = "## Quick start\n\n1. Press <kbd>z</kbd>.";
    const last = "## If something goes wrong\n\nPress <kbd>z</kbd>.";
    assert.deepEqual(shortcuts("<kbd>j</kbd>", step), unknown);
    assert.deepEqual(shortcuts("<kbd>j</kbd>", "", last), unknown);
});

test("only a feature page has to list a shortcut", () => {
    const step = "Press <kbd>z</kbd>.";
    for (const pageType of ["plain", "provider", "troubleshooting", "reference"]) {
        assert.deepEqual(checkShortcuts("hosts/x", pageType, "Text.", REFERENCE), []);
        assert.match(checkShortcuts("hosts/x", pageType, step, REFERENCE)[0], /"z"/);
    }
});

test("a shortcut of another program passes on its own page only", () => {
    const step = "Press <kbd>Cmd+Shift+P</kbd> or <kbd>Ctrl+Shift+P</kbd>.";
    const check = (id) => checkShortcuts(id, "plain", step, REFERENCE);
    assert.deepEqual(check("ai/connect-a-client"), []);
    assert.equal(check("hosts/x").length, 2);
});

test("a label in code is not a shortcut", () => {
    const rows = "<kbd>j</kbd> `<kbd>z</kbd>`\n\n```md\n<kbd>z</kbd>\n```";
    assert.deepEqual(shortcuts(rows), []);
    const reference = "```md\n<kbd>j</kbd>\n```";
    const page = "## Shortcuts\n\n<kbd>j</kbd>";
    assert.match(checkShortcuts("hosts/x", "feature", page, reference)[0], /"j"/);
});

test("a Shortcuts section without a shortcut is reported", () => {
    assert.match(shortcuts("| `j` | Down |")[0], /lists no shortcut/);
});

test("a tag with attributes, in capitals or over lines is seen", () => {
    for (const tag of [
        '<kbd class="a">z</kbd>', "<kbd title='a > b'>z</kbd>",
        "<kbd class={a > b}>z</kbd>", "<KBD>z</KBD>", "<Kbd>z</kbd>",
        "<kbd\n  class=\"a\"\n>\n  z\n</kbd\n>",
    ]) {
        assert.match(shortcuts(`<kbd>j</kbd> ${tag}`)[0] ?? "", /"z"/, tag);
        const known = `<kbd>j</kbd> ${tag.replace("z", "G")}`;
        assert.deepEqual(shortcuts(known), [], tag);
    }
    assert.match(shortcuts("<KBD>J</KBD>")[0], /"J"/);
    assert.deepEqual(shortcuts("<kbd>j</kbd> <kbdx>z</kbdx>"), []);
});

test("a shortcut in a comment does not count", () => {
    for (const comment of [
        "{/* <kbd>z</kbd> */}", "<!-- <kbd>z</kbd> -->",
        "{/*\n\n<kbd>z</kbd>\n\n*/}", "<!-- don`t\n<kbd>z</kbd> -->",
    ]) {
        assert.deepEqual(shortcuts(`<kbd>j</kbd>\n${comment}`), [], comment);
        const page = "## Shortcuts\n\n<kbd>z</kbd>";
        assert.match(checkShortcuts("hosts/x", "feature", page, comment)[0] ?? "", /"z"/, comment);
    }
    const heading = "{/*\n## Shortcuts\n*/}\n\n## Shortcuts\n\n<kbd>z</kbd>";
    assert.match(checkShortcuts("hosts/x", "feature", heading, REFERENCE)[0], /"z"/);
});

test("a comment mark in code does not hide a shortcut", () => {
    const rows = "<kbd>j</kbd> `<!--` <kbd>z</kbd> `-->`";
    assert.match(shortcuts(rows)[0] ?? "", /"z"/);
});

test("the Shortcuts heading may have closing hashes", () => {
    for (const heading of ["## Shortcuts ##", "##  Shortcuts #", " ## Shortcuts"]) {
        const next = "## Next ##\n\n<kbd>j</kbd>";
        const check = (rows) => checkShortcuts(
            "hosts/x", "feature", `${heading}\n\n${rows}\n\n${next}`, REFERENCE,
        );
        assert.deepEqual(check("<kbd>j</kbd>"), [], heading);
        assert.match(check("None.")[0], /lists no shortcut/, heading);
    }
});

test("a smaller heading stays inside the Shortcuts section", () => {
    assert.deepEqual(shortcuts("### In the list\n\n<kbd>j</kbd>"), []);
});

test("Shortcuts may be the last section", () => {
    const page = "## Quick start\n\nGo.\n\n## Shortcuts\n\n<kbd>j</kbd>";
    assert.deepEqual(checkShortcuts("hosts/x", "feature", page, REFERENCE), []);
});

test("an entity in a label is the character", () => {
    const page = "## Shortcuts\n\n<kbd>&lt;</kbd> <kbd>&gt;</kbd> <kbd>&amp;</kbd>";
    const plain = "<kbd><</kbd> <kbd>></kbd> <kbd>&</kbd>";
    assert.deepEqual(checkShortcuts("hosts/x", "feature", page, plain), []);
    assert.match(shortcuts("<kbd>&lt;</kbd>")[0], /"<"/);
    assert.match(shortcuts("<kbd>&amp;lt;</kbd>")[0], /"&lt;"/);
});

test("a sentence that opens like an added fact is reported", () => {
    const openers = [
        "Also check the port.", "Note: the port is 22.", "Additionally, set it.",
        "In addition, set the port.", "As of this release it works.",
        "Please note that it works.", "Update: the port is 22.",
    ];
    for (const text of openers) {
        const found = checkPage(page("plain"), `Set the port.\n\n${text}\n`, WORDS);
        assert.equal(found.length, 1, text);
        assert.match(found[0], /opens with/, text);
    }
});

test("an opener is only reported at the start of a sentence", () => {
    const md = "Check the port. Then check the user also.\n\n" +
        "- New servers: a server can have no address yet.\n" +
        "- Notes in the list: a profile with a note does not work.\n" +
        "- Edit the file in a text editor.\n\nNote\n\nThe port is 22.\n";
    assert.deepEqual(checkPage(page("plain"), md, WORDS), []);
});

test("an opener in a list item is reported", () => {
    const found = checkPage(page("plain"), "1. Press a\n2. Also press b\n", WORDS);
    assert.match(found[0] ?? "", /opens with "Also"/);
});

test("a heading for loose facts is reported at every level", () => {
    for (const heading of ["## Notes", "### Additional notes", "#### more"]) {
        const found = checkPage(page("plain"), `${heading}\n\nText.\n`, WORDS);
        assert.match(found[0] ?? "", /collects loose facts/, heading);
    }
    const named = "## Good to know\n\nText.\n\n## Updates\n\nText.\n";
    assert.deepEqual(checkPage(page("plain"), named, WORDS), []);
});

test("a release number in a sentence is reported", () => {
    const releases = [
        "Since 4.2 the list sorts by name.", "This is new in purple 4.2.",
        "It works from version 4.2.0 on.", "You need purple v4.2 for this.",
    ];
    for (const text of releases) {
        const found = checkPage(page("plain"), `${text}\n`, WORDS);
        assert.match(found[0] ?? "", /names a release/, text);
    }
});

test("a number that is no release passes", () => {
    const md = "OpenSSH 8.2 or newer works. It waits 0.5 seconds.\n\n" +
        "Run `purple 4.2` from 10.0.0.1 in your terminal.\n";
    assert.deepEqual(checkPage(page("plain"), md, WORDS), []);
});

test("a long block that is on a page twice is reported", () => {
    const block = "Select the provider and press Enter. If the provider has more " +
        "than one account, Enter shows the accounts first so pick one.";
    const md = `## One\n\n${block}\n\n## Two\n\n${block}\n`;
    const found = checkPage(page("plain"), md, WORDS);
    assert.equal(found.length, 1);
    assert.match(found[0], /the same text is there 2 times/);
});

test("a short step may come back on a page", () => {
    const md = "1. Press Tab until you are in the user field.\n\nText.\n\n" +
        "1. Press Tab until you are in the user field.\n";
    assert.deepEqual(checkPage(page("plain"), md, WORDS), []);
});

test("two blocks that differ in a command are not the same text", () => {
    const block = (prefix) => `Set the Password Source field of the host to ` +
        `\`${prefix}\`, followed by the vault, the item and the field. See the example.`;
    const md = `${block("op://")}\n\n${block("bw:")}\n`;
    assert.deepEqual(checkPage(page("plain"), md, WORDS), []);
    const twice = `${block("op://")}\n\n${block("op://")}\n`;
    assert.match(checkPage(page("plain"), twice, WORDS)[0], /2 times/);
});
