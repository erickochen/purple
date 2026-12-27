// Checks the messages of purple that the docs quote. A quote is a code span
// that reads as a sentence. Each one has to match a text in the source code,
// so a message that changes in purple fails here until the page follows.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DOCS_PAGES = "site/docs/src/content/docs";
const SOURCE = "src";
// The CLI reference comes from the binary.
const GENERATED_PAGES = ["reference/cli.md"];
// An inline test module: the attribute, the `mod` line and its indent.
const TEST_MODULE = /^([ \t]*)#\[cfg\(test\)\]\s*\n\s*(?:pub(?:\(crate\))? )?mod \w+ \{/m;
const TEST_FILE = /tests\.rs$/;
const STRING = /"((?:[^"\\]|\\.)*)"/gs;
const PLACEHOLDER = /\{[^}]*\}/;
const FENCE = /```.*?```/gs;
const CODE_SPAN = /`([^`\n]+)`/g;
// A quote is a sentence: a capital first, a full stop or the like last.
const SENTENCE_END = /[.?!]$/;
const SENTENCE_MIN_WORDS = 3;
// A message can open with the name of the app, which has no capital.
const OWN_NAME = "purple ";
// Under this many fixed characters a text matches too much to prove a quote.
const FIXED_MIN_CHARS = 10;

// Quotes that no single source text holds. purple joins the first group from
// several texts. `ssh` prints the second group.
export const KNOWN_QUOTES = [
    "Pushed to 1 host(s). 1 failed. Failed: web-2.",
    "Pushed to <number> host(s). <number> failed. Failed: <hosts>.",
    "Press ? anytime for help.",
    "Reason: runs as root (sudo).",
    "Reason: 'systemctl restart': changes running state.",
    "Proxmox VE: Resolving IPs (12/200)...",
    "Permission denied (publickey).",
    "Permission denied (password).",
    "Permissions 0644 for '/home/deploy/.ssh/id_ed25519' are too open.",
];

const oneLine = (text) => text.replace(/\s+/g, " ");

function filesBelow(dir, keep, found = []) {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = join(dir, entry.name);
        if (entry.isDirectory()) filesBelow(path, keep, found);
        else if (keep(path)) found.push(path);
    }
    return found;
}

// A Rust source without its inline test modules. A module ends at the closing
// brace with the indent of its attribute.
export function withoutTestModules(code) {
    let kept = "";
    let rest = code;
    for (;;) {
        const found = rest.match(TEST_MODULE);
        if (!found) return kept + rest;
        kept += rest.slice(0, found.index);
        const closing = `\n${found[1]}}`;
        const end = rest.indexOf(closing, found.index + found[0].length - 1);
        if (end < 0) return kept;
        rest = rest.slice(end + closing.length);
    }
}

// The texts in a Rust source, without its test modules. Each is split at its
// placeholders, so `Removed {}.` gives `Removed ` and `.`.
export function sourceTexts(code) {
    const production = withoutTestModules(code);
    const texts = [];
    for (const [, raw] of production.matchAll(STRING)) {
        const text = oneLine(
            raw.replace(/\\\n\s*/g, "").replace(/\\n/g, " ").replace(/\\(["'])/g, "$1"),
        );
        const parts = text.split(PLACEHOLDER).map((part, index, all) =>
            index === all.length - 1 ? part.trimEnd() : part,
        );
        const fixed = parts.reduce((sum, part) => sum + part.length, 0);
        if (fixed >= FIXED_MIN_CHARS) texts.push({ text, parts });
    }
    return texts;
}

// The code spans of a page that read as a sentence.
export function quotes(markdown) {
    const found = [];
    for (const [, span] of markdown.replace(FENCE, "").matchAll(CODE_SPAN)) {
        const words = span.trim().split(/\s+/).length;
        const opens = span[0] !== span[0].toLowerCase() || span.startsWith(OWN_NAME);
        if (words >= SENTENCE_MIN_WORDS && opens && SENTENCE_END.test(span.trim())) {
            found.push(span);
        }
    }
    return found;
}

const ONLY_PUNCTUATION = /^[.?!]*$/;
// A placeholder between two parts holds a name or a number, not a sentence.
const SENTENCE_BREAK = ". ";

// True when `line` from `pos` on follows the parts from `index` on. A
// placeholder between two parts stands for any text. The line may stop inside
// a part. `fixed` counts the characters that parts have matched so far.
function follows(line, parts, index, pos, fixed) {
    if (index === parts.length) {
        const openEnd = parts[parts.length - 1] === "";
        const done = openEnd || ONLY_PUNCTUATION.test(line.slice(pos));
        return done && fixed >= FIXED_MIN_CHARS;
    }
    const part = parts[index];
    if (part === "") return follows(line, parts, index + 1, pos, fixed);
    for (let at = line.indexOf(part, pos); at >= 0; at = line.indexOf(part, at + 1)) {
        if (line.slice(pos, at).includes(SENTENCE_BREAK)) break;
        if (follows(line, parts, index + 1, at + part.length, fixed + part.length)) return true;
    }
    // The line stops inside this part.
    for (let length = Math.min(part.length, line.length - pos); length > 0; length--) {
        if (!line.endsWith(part.slice(0, length))) continue;
        const gap = line.slice(pos, line.length - length);
        return !gap.includes(SENTENCE_BREAK) && fixed + length >= FIXED_MIN_CHARS;
    }
    return false;
}

// True when `quote` is a source text or a piece of one. It has to start where
// a fixed part of the text is and follow the parts after it in their order. A
// text that opens with a placeholder may open the quote with any words.
export function isQuoted(quote, texts) {
    const line = oneLine(quote);
    const core = line.replace(/[.?!]+$/, "");
    return texts.some(({ text, parts }) => {
        if (core.length >= FIXED_MIN_CHARS && text.includes(core)) return true;
        if (parts[0] === "" && follows(line, parts, 1, 0, 0)) return true;
        return parts.some((part, index) => {
            for (let skip = 0; skip < part.length; skip++) {
                const tail = part.slice(skip);
                if (line.startsWith(tail) && follows(line, parts, index + 1, tail.length, tail.length)) {
                    return true;
                }
            }
            return false;
        });
    });
}

// One message per quote that no source text matches.
export function quoteProblems(pages, texts, known = []) {
    const problems = [];
    for (const { id, markdown } of pages) {
        for (const quote of new Set(quotes(markdown))) {
            if (!known.includes(quote) && !isQuoted(quote, texts)) {
                problems.push(`${id}: purple has no message "${quote}"`);
            }
        }
    }
    return problems;
}

export function checkQuotes(root = ROOT) {
    const texts = filesBelow(
        join(root, SOURCE),
        (path) => path.endsWith(".rs") && !TEST_FILE.test(path),
    ).flatMap((path) => sourceTexts(readFileSync(path, "utf8")));
    const pagesDir = join(root, DOCS_PAGES);
    const pages = filesBelow(pagesDir, (path) => /\.mdx?$/.test(path))
        .map((path) => ({ id: relative(pagesDir, path), markdown: readFileSync(path, "utf8") }))
        .filter(({ id }) => !GENERATED_PAGES.includes(id));
    const everything = pages.map(({ markdown }) => markdown).join("\n");
    const unused = KNOWN_QUOTES.filter((quote) => !everything.includes(`\`${quote}\``)).map(
        (quote) => `KNOWN_QUOTES lists "${quote}", which no page quotes`,
    );
    return [...quoteProblems(pages, texts, KNOWN_QUOTES), ...unused];
}
