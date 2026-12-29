import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";
import starlightLinksValidator from "starlight-links-validator";
import starlightLlmsTxt from "starlight-llms-txt";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { sharedValues } from "../../scripts/site/version.mjs";
import { satteri } from "@astrojs/markdown-satteri";
import { placeholderPlugin } from "./src/placeholders.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const shared = sharedValues(repoRoot, process.env, new Date());
// Tabs with one page each. They share one sidebar group.
const TAB_PAGES = ["tunnels", "containers", "snippets", "keys"];

// A sidebar group that lists the pages of one folder.
function group(label, directory) {
    return { label, collapsed: true, items: [{ autogenerate: { directory } }] };
}

export default defineConfig({
    site: "https://getpurple.sh",
    base: "/docs",
    outDir: "../dist/docs",
    markdown: {
        processor: satteri({
            mdastPlugins: [placeholderPlugin(shared.values)],
        }),
    },
    integrations: [
        starlight({
            title: "purple",
            description: "Docs for purple, the terminal SSH manager.",
            // The logo spells the name, so it stands in for the title text.
            logo: {
                src: "./src/assets/purple-logo.svg",
                replacesTitle: true,
            },
            customCss: ["./src/styles/purple.css"],
            components: {
                Footer: "./src/components/Footer.astro",
                Hero: "./src/components/Hero.astro",
                SocialIcons: "./src/components/SocialIcons.astro",
            },
            social: [
                {
                    icon: "github",
                    label: "GitHub",
                    href: "https://github.com/erickochen/purple",
                },
            ],
            lastUpdated: true,
            routeMiddleware: "./src/routeData.ts",
            plugins: [
                starlightLinksValidator(),
                starlightLlmsTxt({
                    projectName: "purple",
                    pageSeparator: "\n\n<<<purple-page>>>\n\n",
                    // Heading anchor links are page chrome, not text.
                    customSelectors: { all: [".sl-anchor-link"] },
                }),
            ],
            // A page title reads "<task> - purple" in the browser tab and in
            // search results.
            titleDelimiter: "-",
            // Every group starts closed. Starlight opens the group of the
            // current page.
            sidebar: [
                group("Start", "start"),
                group("Hosts", "hosts"),
                group("Sign-in", "sign-in"),
                { label: "More tabs", collapsed: true, items: TAB_PAGES },
                group("AI", "ai"),
                group("Providers", "providers"),
                group("Reference", "reference"),
                group("Troubleshooting", "troubleshooting"),
            ],
        }),
    ],
});
