#!/usr/bin/env node
// Generate site/worker.generated.ts for deploy.
//
// The content lives in site/page.html, site/demo.js, site/install.sh,
// site/indexnow-key.txt, site/docs/llms-intro.md and assets/demo/demo.json.
// llms.txt, llms-full.txt and the sitemap come from the docs build in
// site/dist/docs, so run build-docs.sh first. This script fills the
// placeholders, inlines the demo script, its first frame and the fallback font
// into the page, then embeds everything into the worker template
// (site/worker.ts, which holds the server logic and empty constants). The
// committed worker.ts is never deployed; worker.generated.ts is. CI runs this
// (site.yml) before the Cloudflare deploy. A local run gives a preview.

import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { assembleDocs, gitLastmod } from "./docs.mjs";
import { sharedValues } from "./version.mjs";

const STARS_PATTERN = /^\d+$/;
// A bundle over this size carries state nobody planned. The limit stays far
// under the 64 MiB a Worker script may hold.
const MAX_DEMO_BUNDLE_BYTES = 4 * 1024 * 1024;
const DEMO_BUNDLE_VERSION = 2;
const DEMO_PAGE_COUNT = 6;
// The page draws the terminal at this size, in CSS pixels.
const FRAME_WIDTH = 1108;
const FRAME_HEIGHT = 712;
// Enough hex digits to tell two bundles apart in a URL.
const DEMO_HASH_LENGTH = 12;
const LEFTOVER_PLACEHOLDER = /__[A-Z][A-Z_]*__/;
const LOGO_SOURCE = /src="logos\/([^"]+)\.(svg|png)"/g;
const LEFTOVER_LOGO = /src=["']?[./]*logos\/[^"'\s>]*/;
// JetBrains Mono subset: the status glyphs Berkeley Mono lacks.
const FALLBACK_FONTS = [
    { weight: 400, file: "ui-mono-regular.woff2" },
    { weight: 700, file: "ui-mono-bold.woff2" },
];

// A local build has no count and leaves the number out.
function resolveStars(env) {
    const stars = env.PURPLE_GITHUB_STARS;
    if (stars === undefined || stars === "") {
        return "";
    }
    if (!STARS_PATTERN.test(stars)) {
        throw new Error(`PURPLE_GITHUB_STARS must be a number, got "${stars}"`);
    }
    return stars;
}

function readDemo(repoRoot) {
    const path = join(repoRoot, "assets", "demo", "demo.json");
    if (!existsSync(path)) {
        throw new Error(
            "assets/demo/demo.json is missing. Regenerate it with " +
                `scripts/render-assets.sh (looked in ${path})`,
        );
    }
    const bytes = statSync(path).size;
    if (bytes > MAX_DEMO_BUNDLE_BYTES) {
        throw new Error(
            `assets/demo/demo.json is ${bytes} bytes, ` +
                `over the limit of ${MAX_DEMO_BUNDLE_BYTES}`,
        );
    }
    const raw = readFileSync(path, "utf8");
    const bundle = JSON.parse(raw);
    if (bundle.version !== DEMO_BUNDLE_VERSION) {
        throw new Error(
            `demo.json has version ${bundle.version}, not ${DEMO_BUNDLE_VERSION}`,
        );
    }
    if (bundle.pages.length !== DEMO_PAGE_COUNT) {
        throw new Error(
            `demo.json holds ${bundle.pages.length} pages, ` +
                `the page needs ${DEMO_PAGE_COUNT}`,
        );
    }
    const width = bundle.cols * bundle.cell_w + 2 * bundle.pad;
    const height = bundle.rows * bundle.cell_h + 2 * bundle.pad;
    if (width !== FRAME_WIDTH || height !== FRAME_HEIGHT) {
        throw new Error(
            `demo frames are ${width} by ${height}, ` +
                `the page draws ${FRAME_WIDTH} by ${FRAME_HEIGHT}`,
        );
    }
    const digest = createHash("sha256").update(raw).digest("hex");
    return { raw, bundle, hash: digest.slice(0, DEMO_HASH_LENGTH) };
}

function fallbackFontCss(repoRoot) {
    return FALLBACK_FONTS.map(({ weight, file }) => {
        const path = join(repoRoot, "assets", "fonts", file);
        const data = readFileSync(path).toString("base64");
        return (
            "@font-face{font-family:'JetBrains Mono';font-style:normal;" +
            `font-weight:${weight};` +
            `src:url(data:font/woff2;base64,${data}) format('woff2');}`
        );
    }).join("");
}

// The page names a logo by its path under site/. The build puts the file itself
// in the page, so a visitor's browser makes no extra request.
function inlineLogos(html, siteDir) {
    const page = html.replace(LOGO_SOURCE, (_, name, extension) => {
        const path = join(siteDir, "logos", `${name}.${extension}`);
        if (!existsSync(path)) {
            throw new Error(`site/logos/${name}.${extension} is missing`);
        }
        const file = readFileSync(path);
        const data =
            extension === "svg"
                ? `image/svg+xml,${encodeURIComponent(file.toString("utf8"))}`
                : `image/png;base64,${file.toString("base64")}`;
        return `src="data:${data}"`;
    });
    const leftover = page.match(LEFTOVER_LOGO);
    if (leftover) {
        throw new Error(`write a logo as src="logos/name.svg" or .png: ${leftover[0]}`);
    }
    return page;
}

// Replacements go through a function, so a `$&` in a value stays literal.
function fill(text, values) {
    let out = text;
    for (const [placeholder, value] of Object.entries(values)) {
        out = out.replaceAll(placeholder, () => value);
    }
    return out;
}

// Order matters: backslash first, otherwise we double-escape our own escapes.
function escapeForTemplate(raw) {
    return raw
        .replace(/\\/g, "\\\\")
        .replace(/`/g, "\\`")
        .replace(/\$\{/g, "\\${");
}

function replaceConstant(worker, constant, body) {
    const startMarker = `const ${constant} = \``;
    const start = worker.indexOf(startMarker);
    if (start === -1) {
        throw new Error(`${constant} not found in worker.ts`);
    }
    const bodyStart = start + startMarker.length;
    const end = worker.indexOf("`;", bodyStart);
    if (end === -1) {
        throw new Error(`closing backtick for ${constant} not found`);
    }
    return worker.slice(0, bodyStart) + body + worker.slice(end);
}

export function build({
    repoRoot,
    env = process.env,
    outPath,
    now = new Date(),
    lastmodOf = gitLastmod(join(repoRoot, "site", "docs")),
}) {
    const siteDir = join(repoRoot, "site");
    const {
        version,
        source: versionSource,
        isoDate,
        values: shared,
    } = sharedValues(repoRoot, env, now);

    const demo = readDemo(repoRoot);
    const intro = fill(
        readFileSync(join(siteDir, "docs", "llms-intro.md"), "utf8"),
        shared,
    );
    // The page list follows the intro, so an empty one would go unnoticed.
    if (intro.trim() === "") {
        throw new Error("site/docs/llms-intro.md is empty");
    }
    const docs = assembleDocs({
        distDir: join(siteDir, "dist"),
        intro,
        lastmodOf,
        today: isoDate,
        docsRoot: join(siteDir, "docs"),
    });
    const demoScriptPath = join(siteDir, "demo.js");
    const demoScript = readFileSync(demoScriptPath, "utf8");
    if (demoScript.includes("</script")) {
        throw new Error("site/demo.js must not contain a closing script tag");
    }
    const { frameMarkup } = createRequire(import.meta.url)(demoScriptPath);
    const firstRows = demo.bundle.pages[0].states[0].rows;
    // The page-only values come first: the demo script is filled before the
    // shared values, so a placeholder inside it would be caught below.
    const pageOnly = {
        __DEMO_SCRIPT__: demoScript,
        __DEMO_FIRST_FRAME__: frameMarkup(demo.bundle, firstRows),
        __DEMO_HASH__: demo.hash,
        __STARS__: resolveStars(env),
        __UI_MONO_FONT_CSS__: fallbackFontCss(repoRoot),
    };

    const documents = [
        {
            constant: "INSTALL_SCRIPT",
            file: join(siteDir, "install.sh"),
            values: shared,
        },
        {
            constant: "LANDING_PAGE",
            file: join(siteDir, "page.html"),
            values: { ...pageOnly, ...shared },
        },
        { constant: "LLMS_TXT", text: docs.llmsTxt },
        { constant: "LLMS_FULL_TXT", text: docs.llmsFullTxt },
        { constant: "SITEMAP", text: docs.sitemap },
    ];

    let worker = readFileSync(join(siteDir, "worker.ts"), "utf8");
    for (const { constant, file, values, text } of documents) {
        let body = text ?? fill(readFileSync(file, "utf8"), values);
        if (constant === "LANDING_PAGE") {
            body = inlineLogos(body, siteDir);
        }
        // Fail loudly rather than deploy a broken site: a placeholder that
        // survived is a typo in a source file, an empty body a missing one.
        const leftover = body.match(LEFTOVER_PLACEHOLDER);
        if (leftover) {
            throw new Error(`unresolved placeholder ${leftover[0]} in ${constant}`);
        }
        if (body.trim() === "") {
            throw new Error(`${constant} is empty (source file missing?)`);
        }
        worker = replaceConstant(worker, constant, escapeForTemplate(body));
    }
    // The bundle goes in as it is on disk, with no placeholder pass.
    worker = replaceConstant(worker, "DEMO_JSON", escapeForTemplate(demo.raw));
    worker = replaceConstant(worker, "DEMO_HASH", demo.hash);
    const indexNowKey = readFileSync(
        join(siteDir, "indexnow-key.txt"),
        "utf8",
    ).trim();
    if (indexNowKey === "") {
        throw new Error("site/indexnow-key.txt is empty");
    }
    worker = replaceConstant(worker, "INDEXNOW_KEY", indexNowKey);

    writeFileSync(outPath, worker);
    return { version, versionSource, isoDate, demoHash: demo.hash };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
    const outPath = join(repoRoot, "site", "worker.generated.ts");
    const result = build({ repoRoot, outPath });
    process.stdout.write(
        `worker.generated.ts written (version ${result.version} ` +
            `from ${result.versionSource}, ${result.isoDate}).\n`,
    );
}
