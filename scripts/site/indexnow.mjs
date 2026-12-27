#!/usr/bin/env node
// Reports changed site URLs to the search engines that take IndexNow.
// Usage: indexnow.mjs <key> [changed file ...]
import { pathToFileURL } from "node:url";

const ORIGIN = "https://getpurple.sh";
const HOST = "getpurple.sh";
const ENDPOINT = "https://api.indexnow.org/indexnow";
const PAGES_DIR = "site/docs/src/content/docs/";
const LANDING_SOURCES = new Set(["site/page.html", "site/demo.js"]);

// With no file list, as on a deploy that follows a release, the landing page
// is the one URL whose content changed.
export function changedUrls(files) {
    if (files.length === 0) {
        return [`${ORIGIN}/`];
    }
    const urls = new Set();
    for (const file of files) {
        if (LANDING_SOURCES.has(file)) {
            urls.add(`${ORIGIN}/`);
        } else if (file.startsWith(PAGES_DIR) && /\.mdx?$/.test(file)) {
            const id = file.slice(PAGES_DIR.length).replace(/\.mdx?$/, "");
            urls.add(id === "index" ? `${ORIGIN}/docs/` : `${ORIGIN}/docs/${id}/`);
        }
    }
    return [...urls];
}

async function main([key, ...files]) {
    if (!key) {
        throw new Error("usage: indexnow.mjs <key> [changed file ...]");
    }
    const urlList = changedUrls(files);
    if (urlList.length === 0) {
        process.stdout.write("no site URL changed, nothing to report\n");
        return;
    }
    const response = await fetch(ENDPOINT, {
        method: "POST",
        headers: { "content-type": "application/json; charset=utf-8" },
        body: JSON.stringify({
            host: HOST,
            key,
            keyLocation: `${ORIGIN}/${key}.txt`,
            urlList,
        }),
    });
    process.stdout.write(
        `IndexNow answered ${response.status} for ${urlList.length} URL(s)\n`,
    );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    await main(process.argv.slice(2));
}
