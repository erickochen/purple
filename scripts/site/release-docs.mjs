// Checks that every line of the newest release in CHANGELOG.md says where the
// docs cover it. site/docs/release-docs.json holds one entry per line: a docs
// page, or `none:` with the reason that no page needs it.
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DOCS_PAGES = "site/docs/src/content/docs";
export const MAP_FILE = "site/docs/release-docs.json";
const SECTION = /^## (\d+\.\d+\.\d+)\b/;
// The lines that tell a user what purple does now.
const USER_LINE = /^- (?:feat|change): (.+)$/;
const NO_PAGE = /^none: \S/;
const PAGE_ENDINGS = [".mdx", ".md", "/index.mdx", "/index.md"];

// The version of the first section and its feat and change lines.
export function newestRelease(changelog) {
    let version = null;
    const lines = [];
    for (const line of changelog.split("\n")) {
        const section = line.match(SECTION);
        if (section) {
            if (version) break;
            version = section[1];
            continue;
        }
        const user = version && line.match(USER_LINE);
        if (user) lines.push(user[1].trim());
    }
    return { version, lines };
}

// One message per line of the release that the map does not settle.
export function releaseProblems(changelog, map, pageExists) {
    const { version, lines } = newestRelease(changelog);
    if (!version) return ["CHANGELOG.md has no release section"];
    const entries = map[version] ?? {};
    const problems = [];
    for (const line of lines) {
        const where = entries[line];
        if (typeof where !== "string" || where === "") {
            problems.push(
                `${version}: "${line}" has no entry in ${MAP_FILE}. ` +
                    "Name the docs page that covers it, or `none:` with the reason",
            );
        } else if (!NO_PAGE.test(where) && !pageExists(where)) {
            problems.push(`${version}: "${line}" names the page ${where}, which does not exist`);
        }
    }
    return problems;
}

// True when `page`, such as `ai/tools-and-limits`, is a docs page.
export function isDocsPage(page, root = ROOT) {
    if (page.startsWith("/") || page.split("/").includes("..")) return false;
    const base = join(root, DOCS_PAGES, page);
    return PAGE_ENDINGS.some((ending) => existsSync(base + ending));
}

export function checkRelease(root = ROOT) {
    const changelog = readFileSync(join(root, "CHANGELOG.md"), "utf8");
    const map = JSON.parse(readFileSync(join(root, MAP_FILE), "utf8"));
    return releaseProblems(changelog, map, (page) => isDocsPage(page, root));
}
