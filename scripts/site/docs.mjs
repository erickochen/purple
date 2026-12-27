// Turns the Astro output in site/dist/docs into what the site serves beside
// the pages: one markdown copy per page, llms.txt, llms-full.txt and the
// sitemap. Every check here fails the build.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import {
    checkPage, checkShortcuts, checkSource, GENERATED_PAGES, SHORTCUTS_PAGE,
    tidyCopy,
} from "./prose.mjs";

// The Starlight config sets this line as the separator between pages.
export const PAGE_MARKER = "<<<purple-page>>>";
const ORIGIN = "https://getpurple.sh";
const DOCS_BASE = "/docs";
const FULL_PAGE_SEPARATOR = "\n\n---\n\n";
const LEFTOVER_PLACEHOLDER = /__[A-Z][A-Z_]*__/;
// A copy that still holds one of these was not rendered to plain markdown.
const COMPONENT_NAMES =
    "Steps|Tabs|TabItem|Aside|Card|CardGrid|LinkCard|FileTree|Badge";
const COMPONENT_TAG = new RegExp(`</?(${COMPONENT_NAMES})\\b|<starlight-`);
// The words the docs avoid, each with the word to use.
const WORD_LIST = new URL("../../site/docs/wordlist.json", import.meta.url);
// Only a link element of this type counts, not a link in the page text.
const MARKDOWN_LINK_TAG = /<link\b[^>]*\stype="text\/markdown"[^>]*>/g;
// Inputs of this step and the sitemap Astro writes. The site serves its own.
const BUILD_ONLY_FILES = [
    "docs/pages.json",
    "docs/llms.txt",
    "docs/llms-small.txt",
    "docs/llms-full.txt",
    "docs/sitemap-index.xml",
    "docs/sitemap-0.xml",
];

export function pageUrl(id) {
    return id === "index"
        ? `${ORIGIN}${DOCS_BASE}/`
        : `${ORIGIN}${DOCS_BASE}/${id}/`;
}

function markdownPath(id) {
    return `${DOCS_BASE}/${id}.md`;
}

function htmlPath(docsDir, id) {
    return id === "index"
        ? join(docsDir, "index.html")
        : join(docsDir, id, "index.html");
}

// Pairs every page of the manifest with its part of llms-full.txt. Only the
// preamble before the first marker may be something other than a page.
function splitPages(full, manifest) {
    const known = new Map(manifest.map((page) => [page.title, page]));
    const byTitle = new Map();
    for (const [index, part] of full.split(PAGE_MARKER).entries()) {
        const segment = part.trim();
        if (!segment.startsWith("# ")) {
            if (index === 0) continue;
            throw new Error(
                `part ${index + 1} of llms-full.txt does not start with ` +
                    "a page heading",
            );
        }
        const title = segment.split("\n", 1)[0].slice(2).trim();
        if (byTitle.has(title)) {
            throw new Error(`two docs pages share the title "${title}"`);
        }
        if (!known.has(title)) {
            throw new Error(
                `"${title}" is in llms-full.txt but not in pages.json`,
            );
        }
        byTitle.set(title, segment);
    }
    for (const page of manifest) {
        if (!byTitle.has(page.title)) {
            throw new Error(
                `docs page "${page.title}" has no content in llms-full.txt`,
            );
        }
    }
    // llms-full.txt has the reading order: the start page first.
    return [...byTitle.entries()].map(([title, segment]) => ({
        ...known.get(title),
        markdown: `${tidyCopy(segment)}\n`,
    }));
}

function checkHtml(docsDir, page) {
    const path = htmlPath(docsDir, page.id);
    if (!existsSync(path)) {
        throw new Error(`docs page "${page.id}" has no HTML at ${path}`);
    }
    const html = readFileSync(path, "utf8");
    if (!html.includes('rel="canonical"')) {
        throw new Error(`docs page "${page.id}" has no canonical link`);
    }
    const copy = markdownPath(page.id);
    const links = html.match(MARKDOWN_LINK_TAG) ?? [];
    if (!links.some((tag) => tag.includes(` href="${copy}"`))) {
        throw new Error(
            `docs page "${page.id}" does not link its markdown copy ${copy}`,
        );
    }
    const leftover = html.match(LEFTOVER_PLACEHOLDER);
    if (leftover) {
        throw new Error(
            `unresolved placeholder ${leftover[0]} in docs page "${page.id}"`,
        );
    }
}

function sitemapXml(urls) {
    const rows = urls
        .map(
            ({ loc, lastmod }) =>
                `  <url><loc>${loc}</loc><lastmod>${lastmod}</lastmod></url>`,
        )
        .join("\n");
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n' +
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' +
        `${rows}\n</urlset>\n`
    );
}

function readSource(docsRoot, page) {
    try {
        return readFileSync(join(docsRoot, page.source), "utf8");
    } catch (cause) {
        throw new Error(
            `docs page "${page.id}" has no readable source: ${cause.message}`,
            { cause },
        );
    }
}

// Every shortcut on a page must be on the shortcuts page. Without that page
// the first shortcut fails the build.
function shortcutProblems(pages, docsRoot) {
    const shortcuts = pages.find((page) => page.id === SHORTCUTS_PAGE);
    const reference = shortcuts ? readSource(docsRoot, shortcuts) : "";
    const problems = pages.flatMap((page) => {
        const source = readSource(docsRoot, page);
        return checkShortcuts(page.id, page.pageType, source, reference);
    });
    if (problems.length > 0 && !shortcuts) {
        return [`there is no page ${SHORTCUTS_PAGE}`];
    }
    return problems;
}

// Holds every page to the writing rules and reports all problems at once.
// Source files are only read with a `docsRoot`.
function checkProse(pages, docsRoot) {
    const words = JSON.parse(readFileSync(WORD_LIST, "utf8"));
    const written = pages.filter((page) => !GENERATED_PAGES.includes(page.id));
    const problems = written.flatMap((page) => {
        const found = checkPage(page, page.markdown, words);
        if (docsRoot === undefined) return found;
        const source = readSource(docsRoot, page);
        return [...found, ...checkSource(page.id, page.pageType, source)];
    });
    if (docsRoot !== undefined) {
        problems.push(...shortcutProblems(written, docsRoot));
    }
    if (problems.length > 0) {
        throw new Error(
            `the docs break the writing rules:\n${problems.join("\n")}`,
        );
    }
}

// Date of the last commit that touched a page. Null for a file git has not
// seen, such as a page that is not committed yet.
export function gitLastmod(docsRoot) {
    return (source) => {
        try {
            const date = execFileSync(
                "git",
                ["log", "-1", "--format=%cs", "--", source],
                { cwd: docsRoot, encoding: "utf8" },
            ).trim();
            return date === "" ? null : date;
        } catch {
            return null;
        }
    };
}

export function assembleDocs({ distDir, intro, lastmodOf, today, docsRoot }) {
    const docsDir = join(distDir, "docs");
    const manifestPath = join(docsDir, "pages.json");
    if (!existsSync(manifestPath)) {
        throw new Error(
            `${manifestPath} is missing. Build the docs first with ` +
                "scripts/site/build-docs.sh",
        );
    }
    const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
    for (const page of manifest) {
        if (!page.pageType) {
            throw new Error(`docs page ${page.id} has no pageType`);
        }
    }
    const full = readFileSync(join(docsDir, "llms-full.txt"), "utf8");
    const pages = splitPages(full, manifest);

    for (const page of pages) {
        checkHtml(docsDir, page);
        if (COMPONENT_TAG.test(page.markdown)) {
            throw new Error(`component tag in the markdown copy of "${page.id}"`);
        }
        const leftover = page.markdown.match(LEFTOVER_PLACEHOLDER);
        if (leftover) {
            throw new Error(
                `unresolved placeholder ${leftover[0]} in docs page "${page.id}"`,
            );
        }
        const out = join(docsDir, `${page.id}.md`);
        mkdirSync(dirname(out), { recursive: true });
        writeFileSync(out, page.markdown);
    }
    checkProse(pages, docsRoot);
    writeFileSync(
        join(distDir, ".assetsignore"),
        `${BUILD_ONLY_FILES.join("\n")}\n`,
    );

    const list = pages
        .map((p) => {
            const url = `${ORIGIN}${markdownPath(p.id)}`;
            return `- [${p.title}](${url}): ${p.description}`;
        })
        .join("\n");
    const llmsTxt =
        `${intro.trim()}\n\n## Docs\n\n${list}\n\n## Full reference\n\n` +
        `- [Every page in one file](${ORIGIN}/llms-full.txt)\n`;
    const llmsFullTxt =
        `${pages.map((p) => p.markdown.trim()).join(FULL_PAGE_SEPARATOR)}\n`;
    const sitemap = sitemapXml([
        { loc: `${ORIGIN}/`, lastmod: today },
        ...pages.map((p) => ({
            loc: pageUrl(p.id),
            lastmod: lastmodOf(p.source) ?? today,
        })),
    ]);
    return { pages, llmsTxt, llmsFullTxt, sitemap };
}
