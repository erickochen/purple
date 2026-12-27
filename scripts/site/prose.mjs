// Checks the prose of the docs pages against the writing rules.

// A sentence a reader can take in at one pass.
export const SENTENCE_MAX_WORDS = 20;
// The CLI reference comes from the binary and follows its help text.
export const GENERATED_PAGES = ["reference/cli"];
// Feature pages in this folder cut across tabs and carry no screen.
const NO_IMAGE_PREFIX = "sign-in/";
const FEATURE_FIRST = "Quick start";
const FEATURE_SHORTCUTS = "Shortcuts";
const FEATURE_LAST = "If something goes wrong";
const FEATURE_DETAILS = "How it works";
// The page that lists every shortcut of purple.
export const SHORTCUTS_PAGE = "reference/keyboard-shortcuts";
// Shortcuts that belong to another program, by page. These two are VS Code.
const OTHER_PROGRAM_SHORTCUTS = {
    "ai/connect-a-client": ["Cmd+Shift+P", "Ctrl+Shift+P"],
};
// Any tag case, attributes and line breaks. A ">" in a value ends no tag.
const KBD =
    /<kbd(?:\s(?:"[^"]*"|'[^']*'|\{[^{}]*\}|[^>"'{}])*)?>([\s\S]*?)<\/kbd\s*>/gi;
const ENTITIES = { "&lt;": "<", "&gt;": ">", "&amp;": "&" };
const ENTITY = /&(?:lt|gt|amp);/g;
// The app writes both `Ctrl-K` and `Ctrl+C`.
const MODIFIER_HYPHEN = /\b(Ctrl|Shift|Alt)-(?=.)/g;
// The slash in `j/k`, not the shortcut `/` itself.
const PAIR_SLASH = /(?<=[^+/])\/(?=.)/;
const PROVIDER_HEADINGS = [
    "Before you start", "Add the provider", "What you get", "Good to know",
];
const PROBLEM_PARTS = ["What you see", "Why", "What to do"];
// Openers of a sentence that hangs a fact behind the text.
const APPENDED_LABELS = ["Note", "NB", "Update", "Edit", "New", "PS"];
const APPENDED_OPENERS = [
    "Also", "Additionally", "In addition", "Furthermore", "Moreover",
    "Please note", "Keep in mind", "As of", "Worth noting", "One more thing",
];
const APPENDED_START = new RegExp(
    String.raw`^(?:(${APPENDED_LABELS.join("|")})\s*:` +
        String.raw`|(${APPENDED_OPENERS.join("|")})\b)`, "i",
);
// Headings of a section that collects loose facts.
const APPENDED_HEADINGS = [
    "Note", "Notes", "More", "Other", "Misc", "Miscellaneous", "Additional",
    "Additional notes", "Additional information", "Also", "Extras", "Addendum",
    "Changes", "What's new",
];
const DEEPEST_HEADING = 6;
// A release number in a sentence, such as "since 4.2" or "purple 4.2".
const RELEASE_MENTION = new RegExp(
    String.raw`\b(?:since|as of|new in|added in|starting (?:with|in)|from version)\s+` +
        String.raw`(?:purple\s+)?(?:version\s+|v)?\d+\.\d+|\bpurple\s+v?\d+\.\d+`,
    "i",
);
// A block this long that is on a page twice was put there twice.
export const REPEAT_MIN_WORDS = 20;

// A fence may open behind quote marks and a list marker.
const FENCE_OPEN =
    /^[ \t]*(?:>[ \t]*)*(?:(?:[-*+]|\d+[.)])[ \t]+)?(`{3,}(?=[^`]*$)|~{3,})/;
const FENCE_CLOSE = /^[ \t]*(?:>[ \t]*)*(`{3,}|~{3,})\s*$/;
// A code span closes with as many backticks and stays within its paragraph.
const CODE_SPAN = /(`+)(?:(?!\n[ \t]*\n)[\s\S])*?\1/g;
// An HTML or MDX comment, or a code span, whichever starts first.
const COMMENT_OR_CODE = new RegExp(
    String.raw`<!--[\s\S]*?-->|\{\/\*[\s\S]*?\*\/\}|${CODE_SPAN.source}`, "g",
);
// Stands for text that is not checked, so the words around it stay apart.
const PLACEHOLDER = "\u00b7";
const BARE_URL = /\bhttps?:\/\/[^\s<>)\]]+/g;
// Link and alt text may hold one level of brackets.
const BRACKET_TEXT = String.raw`(?:\\.|[^\[\]\\]|\[[^\[\]]*\])`;
const IMAGE = new RegExp(String.raw`!\[${BRACKET_TEXT}*\]\([^)]*\)`, "g");
const LINK = new RegExp(String.raw`\[(${BRACKET_TEXT}*)\]\([^)]*\)`, "g");
// The rendered text of a link card: a link with the description right behind.
const LINK_CARD = new RegExp(
    String.raw`^(\[${BRACKET_TEXT}*\]\([^)]*\))(?=[A-Z0-9])`, "gm",
);
// A code span, or an escaped tilde at the start of a path such as `~/.ssh`.
const CODE_OR_TILDE = new RegExp(
    String.raw`${CODE_SPAN.source}|(?<=^|\s)\\~(?=\/)`, "gm",
);
const IMAGE_WITH_ALT = new RegExp(String.raw`!\[${BRACKET_TEXT}+\]\(`);
// An HTML or component image tag. A ">" in quotes or braces does not end it.
const IMAGE_TAG =
    /<(?:img|Image)(?=[\s/>])(?:"[^"]*"|'[^']*'|\{[^{}]*\}|[^>"'{}])*>/g;
// An `alt` attribute with a value that is not blank.
const FILLED_ALT = new RegExp(
    String.raw`\salt\s*=\s*(?:"[^"]*[^"\s][^"]*"|'[^']*[^'\s][^']*'` +
        String.raw`|\{(?!\s*(?:""|'')\s*\})[^}]+\})`,
);
// `inside` never ends a sentence. `maybeLast` ends one before a capital.
const ABBREVIATIONS = {
    inside: ["e.g", "i.e", "vs", "cf", "approx"],
    maybeLast: ["etc", "no"],
};
const anyOf = (list) =>
    String.raw`(?<![\w-])(?:${list.join("|").replaceAll(".", "\\.")})\.`;
// The space after a full stop, unless an abbreviation goes on there.
const SENTENCE_BREAK = new RegExp(
    `(?<!${anyOf(ABBREVIATIONS.inside)})` +
        String.raw`(?<!${anyOf(ABBREVIATIONS.maybeLast)}(?=\s+[a-z0-9]))` +
        String.raw`(?<=[.!?]|[.!?]["'”’)\]])\s+`,
);

// Splits text into lines and marks the ones in a fenced block, fence lines
// included. `open` tells if the last block has no closing fence.
function scanFences(markdown) {
    let fence = null;
    const lines = markdown.split("\n").map((text) => {
        if (fence === null) {
            const open = text.match(FENCE_OPEN);
            if (!open) return { text, fenced: false };
            fence = open[1];
        } else if (text.match(FENCE_CLOSE)?.[1].startsWith(fence)) {
            fence = null;
        }
        return { text, fenced: true };
    });
    return { lines, open: fence !== null };
}

// Replaces every line of a fenced block, by default with an empty line.
function stripFences(markdown, filler = "") {
    return scanFences(markdown)
        .lines.map(({ text, fenced }) => (fenced ? filler : text))
        .join("\n");
}

// Applies `change` to each run of lines between fenced blocks.
export function outsideFences(markdown, change) {
    const runs = [];
    for (const { text, fenced } of scanFences(markdown).lines) {
        const last = runs[runs.length - 1];
        if (last?.fenced === fenced) last.lines.push(text);
        else runs.push({ fenced, lines: [text] });
    }
    return runs
        .map(({ fenced, lines }) => {
            const text = lines.join("\n");
            return fenced ? text : change(text);
        })
        .join("\n");
}

// Makes a markdown copy easier to read: a link card gets a colon behind its
// title and a home folder path loses its backslash.
export function tidyCopy(markdown) {
    return outsideFences(markdown, (text) =>
        text
            .replace(LINK_CARD, "$1: ")
            .replace(CODE_OR_TILDE, (match) => (match === "\\~" ? "~" : match)),
    );
}

// The text a reader sees. An underscore inside a name stays.
function plain(text) {
    return text
        .replace(CODE_SPAN, "code")
        .replace(IMAGE, "")
        .replace(LINK, "$1")
        .replace(/\\(?=[!-/:-@[-`{-~])/g, "")
        .replace(/\*|(?<![A-Za-z0-9])_|_(?![A-Za-z0-9])/g, "");
}

// Prose blocks: no code blocks, tables or headings. A list item is one block.
function proseBlocks(markdown) {
    const blocks = [];
    let current = [];
    const flush = () => {
        if (current.length) blocks.push(current.join(" "));
        current = [];
    };
    for (const raw of stripFences(markdown).split("\n")) {
        const line = raw.trim().replace(/^(?:>[ \t]*)+/, "");
        if (!line || /^#{1,6}\s/.test(line) || line.startsWith("|")) {
            flush();
            continue;
        }
        const item = line.match(/^(?:[-*+]|\d+[.)])\s+(.*)$/);
        if (item) {
            flush();
            current.push(item[1]);
            continue;
        }
        current.push(line);
    }
    flush();
    return blocks;
}

// The sentences of the prose blocks.
export function sentences(markdown) {
    return proseBlocks(markdown).flatMap((block) =>
        plain(block)
            .split(SENTENCE_BREAK)
            .map((s) => s.trim())
            .filter(Boolean),
    );
}

function wordCount(sentence) {
    return sentence.split(/\s+/).filter((w) => /[A-Za-z0-9]/.test(w)).length;
}

function headings(markdown, level = 2) {
    const mark = "#".repeat(level);
    return stripFences(markdown)
        .split("\n")
        .filter((line) => line.startsWith(`${mark} `))
        .map((line) => line.slice(level + 1).trim());
}

function longSentences(id, markdown) {
    return sentences(markdown)
        .map((s) => [s, wordCount(s)])
        .filter(([, count]) => count > SENTENCE_MAX_WORDS)
        .map(([s, count]) => `${id}: sentence has ${count} words: "${s}"`);
}

// A hyphenated compound is one word. The last word may be a plural.
function wordPattern(word) {
    const body = word.replace(/ /g, "\\s+");
    return new RegExp(`(?<![\\w-])${body}(?:e?s)?(?![\\w-])`, "i");
}

function listedWords(id, markdown, words) {
    const unchecked = stripFences(markdown).replace(CODE_SPAN, PLACEHOLDER);
    const text = plain(unchecked).replace(BARE_URL, PLACEHOLDER);
    const problems = [];
    for (const entry of words) {
        if ((entry.except ?? []).includes(id)) continue;
        for (const word of entry.not) {
            if (!wordPattern(word).test(text)) continue;
            const instead = entry.use ? `, use "${entry.use}"` : ", leave it out";
            problems.push(`${id}: found "${word}"${instead}`);
        }
    }
    return problems;
}

// Text that was hung on a page: an opener such as "Also", a heading for loose
// facts or a release number. The fact belongs where the page covers it.
function appendedText(id, markdown) {
    const problems = [];
    for (const sentence of sentences(markdown)) {
        const opener = sentence.match(APPENDED_START);
        if (opener) {
            problems.push(
                `${id}: a sentence opens with "${opener[1] ?? opener[2]}", ` +
                    `put the fact where the page covers it: "${sentence}"`,
            );
        }
        if (RELEASE_MENTION.test(sentence)) {
            problems.push(
                `${id}: a sentence names a release, say what purple does ` +
                    `now: "${sentence}"`,
            );
        }
    }
    const loose = APPENDED_HEADINGS.map((name) => name.toLowerCase());
    for (let level = 2; level <= DEEPEST_HEADING; level += 1) {
        for (const name of headings(markdown, level)) {
            if (!loose.includes(name.toLowerCase())) continue;
            problems.push(
                `${id}: the heading "${name}" collects loose facts, ` +
                    "name the subject",
            );
        }
    }
    return problems;
}

// A long block that is on the page more than once. Code stays in the text, so
// two blocks that differ in a command are two blocks.
function repeatedBlocks(id, markdown) {
    const counts = new Map();
    for (const block of proseBlocks(markdown)) {
        const text = block.replace(/\s+/g, " ").trim();
        if (wordCount(plain(text)) < REPEAT_MIN_WORDS) continue;
        counts.set(text, (counts.get(text) ?? 0) + 1);
    }
    return [...counts]
        .filter(([, count]) => count > 1)
        .map(([text, count]) => `${id}: the same text is there ${count} times: "${text}"`);
}

function featureHeadings(id, markdown) {
    const h2 = headings(markdown);
    const problems = [];
    if (h2[0] !== FEATURE_FIRST) {
        problems.push(`${id}: the first heading must be "${FEATURE_FIRST}"`);
    }
    if (h2[h2.length - 1] !== FEATURE_LAST) {
        problems.push(`${id}: the last heading must be "${FEATURE_LAST}"`);
    }
    if (!h2.includes(FEATURE_SHORTCUTS)) {
        problems.push(`${id}: missing the "${FEATURE_SHORTCUTS}" heading`);
    } else if (h2[h2.length - 2] !== FEATURE_SHORTCUTS) {
        problems.push(
            `${id}: "${FEATURE_SHORTCUTS}" must be the second to last heading`,
        );
    }
    const repeated = new Set(h2.filter((name, i) => h2.indexOf(name) !== i));
    for (const name of repeated) {
        problems.push(`${id}: the heading "${name}" is there more than once`);
    }
    return problems;
}

// The trimmed lines of each h2 section, with the heading apart. A code block
// counts as text.
function sectionLines(markdown) {
    return stripFences(markdown, PLACEHOLDER)
        .split(/^## /m)
        .slice(1)
        .map((section) => {
            const [title, ...lines] = section.split("\n").map((l) => l.trim());
            return { title, lines };
        });
}

// A smaller heading alone is not text.
function hasText(lines) {
    return lines.some((line) => line !== "" && !/^#{1,6}\s/.test(line));
}

function providerHeadings(id, markdown) {
    const sections = sectionLines(markdown);
    return PROVIDER_HEADINGS.flatMap((name, i) => {
        if (sections[i]?.title !== name) {
            return [`${id}: heading "${name}" is missing or out of order`];
        }
        return hasText(sections[i].lines) ? [] : [`${id}: "${name}" has no text`];
    });
}

function troubleshootingParts(id, markdown) {
    const sections = sectionLines(markdown);
    if (sections.length === 0) {
        return [`${id}: a troubleshooting page needs at least one problem heading`];
    }
    return sections.flatMap(({ title, lines }) => {
        const starts = [];
        for (const part of PROBLEM_PARTS) {
            const at = lines.indexOf(`**${part}**`, starts.at(-1) ?? 0);
            if (at === -1) {
                return [`${id}: "${title}" has no "${part}" part in order`];
            }
            starts.push(at + 1);
        }
        const ends = [...starts.slice(1).map((start) => start - 1), lines.length];
        return PROBLEM_PARTS.filter(
            (_, i) => !hasText(lines.slice(starts[i], ends[i])),
        ).map((part) => `${id}: "${title}" has no text under "${part}"`);
    });
}

// Checks the markdown copy of a page.
export function checkPage({ id, pageType }, markdown, words) {
    const problems = [
        ...longSentences(id, markdown),
        ...listedWords(id, markdown, words),
        ...appendedText(id, markdown),
        ...repeatedBlocks(id, markdown),
    ];
    if (pageType === "feature") problems.push(...featureHeadings(id, markdown));
    if (pageType === "provider") problems.push(...providerHeadings(id, markdown));
    if (pageType === "troubleshooting") {
        problems.push(...troubleshootingParts(id, markdown));
    }
    return problems;
}

// Source without fenced blocks, comments and code spans.
function withoutCode(source) {
    return stripFences(source).replace(COMMENT_OR_CODE, PLACEHOLDER);
}

// The labels in the `<kbd>` tags. A combination is written with a plus and a
// pair such as `j/k` gives two labels. Case counts: `k` is not `K`.
function shortcutLabels(text) {
    const labels = [...text.matchAll(KBD)].flatMap(([, label]) =>
        label
            .trim()
            .replace(/\s+/g, " ")
            .replace(ENTITY, (entity) => ENTITIES[entity])
            .replace(MODIFIER_HYPHEN, "$1+")
            .split(PAIR_SLASH),
    );
    return new Set(labels);
}

// Text under the heading, up to the next one of the same level.
function sectionText(text, title) {
    const section = text
        .split(/^ {0,3}##[ \t]+/m)
        .slice(1)
        .find((part) => {
            const heading = part.split("\n", 1)[0];
            return heading.replace(/\s+#+\s*$/, "").trim() === title;
        });
    return section ?? "";
}

// Compares every shortcut on a page with the shortcuts page. A feature page
// also needs shortcuts in its own section.
export function checkShortcuts(id, pageType, source, reference) {
    const text = withoutCode(source);
    const known = shortcutLabels(withoutCode(reference));
    for (const label of OTHER_PROGRAM_SHORTCUTS[id] ?? []) known.add(label);
    const problems = [...shortcutLabels(text)]
        .filter((label) => !known.has(label))
        .map((label) => `${id}: the shortcut "${label}" is not on ${SHORTCUTS_PAGE}`);
    if (
        pageType === "feature" &&
        shortcutLabels(sectionText(text, FEATURE_SHORTCUTS)).size === 0
    ) {
        problems.push(`${id}: the "${FEATURE_SHORTCUTS}" section lists no shortcut`);
    }
    return problems;
}

// Checks the source file of a page.
export function checkSource(id, pageType, source) {
    const text = stripFences(source).replace(CODE_SPAN, PLACEHOLDER);
    const problems = [];
    if (scanFences(source).open) {
        problems.push(`${id}: a code block is not closed`);
    }
    const tags = text.match(IMAGE_TAG) ?? [];
    if (/!\[\s*\]\(/.test(text) || tags.some((tag) => !FILLED_ALT.test(tag))) {
        problems.push(`${id}: an image has no alt text`);
    }
    if (pageType === "feature" && !id.startsWith(NO_IMAGE_PREFIX)) {
        const head = text.split(`## ${FEATURE_FIRST}`)[0];
        if (!IMAGE_WITH_ALT.test(head)) {
            problems.push(
                `${id}: a feature page needs its screen above ${FEATURE_FIRST}`,
            );
        }
    }
    if (
        pageType === "feature" &&
        !text.includes(`<summary>${FEATURE_DETAILS}</summary>`)
    ) {
        problems.push(`${id}: missing the "${FEATURE_DETAILS}" block`);
    }
    return problems;
}
