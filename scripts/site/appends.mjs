// Lists the places where a change only adds lines to a docs page. A change to
// purple reworks the text of a page, so lines with nothing changed around
// them are worth a second look. A new page or a new section is left out.
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const DOCS_PAGES = "site/docs/src/content/docs";
// The CLI reference comes from the binary.
const GENERATED_FILES = [`${DOCS_PAGES}/reference/cli.md`];
const FILE_LINE = /^\+\+\+ b\/(.*)$/;
// Old start and count, new start and count. A count that is left out is 1.
const HUNK_LINE = /^@@ -\d+(?:,(\d+))? \+(\d+)(?:,\d+)? @@/;
const HEADING = /^#{1,6}\s/;
// Lines that carry no text for the reader.
const NO_TEXT = /^\s*$|^import\s/;

// The hunks of a diff without context lines that only add text. Each one has
// the file, the first new line and the number of lines with text.
export function addedOnly(diff) {
    const found = [];
    let file = null;
    let hunk = null;
    const close = () => {
        if (!hunk) return;
        const text = hunk.lines.filter((line) => !NO_TEXT.test(line));
        const section = hunk.lines.some((line) => HEADING.test(line));
        if (hunk.removed === 0 && text.length > 0 && !section) {
            found.push({ file, line: hunk.start, count: text.length });
        }
        hunk = null;
    };
    for (const line of diff.split("\n")) {
        const name = line.match(FILE_LINE);
        if (name) {
            close();
            file = GENERATED_FILES.includes(name[1]) ? null : name[1];
            continue;
        }
        const head = line.match(HUNK_LINE);
        if (head) {
            close();
            if (file !== null) {
                hunk = {
                    removed: Number(head[1] ?? 1),
                    start: Number(head[2]),
                    lines: [],
                };
            }
            continue;
        }
        if (hunk && line.startsWith("+")) hunk.lines.push(line.slice(1));
    }
    close();
    return found;
}

export function report(found) {
    return found.map(
        ({ file, line, count }) =>
            `${file}:${line}: ${count} line(s) added and nothing around them ` +
            "changed. Check that the text is part of the page.",
    );
}

// Changes to pages that exist in the last commit. New pages are left out.
function docsDiff(repoRoot) {
    return execFileSync(
        "git",
        ["diff", "--unified=0", "--diff-filter=M", "HEAD", "--", DOCS_PAGES],
        { cwd: repoRoot, encoding: "utf8" },
    );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
    const lines = report(addedOnly(docsDiff(repoRoot)));
    if (lines.length > 0) {
        console.log(`NOTE: ${lines.length} place(s) in the docs only add text:`);
        console.log(lines.join("\n"));
    }
}
