// Adds the markdown copy link and the structured data to every page head.
import { defineRouteMiddleware } from "@astrojs/starlight/route-data";

// BASE_URL may or may not end in a slash.
const BASE = import.meta.env.BASE_URL.replace(/\/$/, "");
// Starlight gives the index page an empty id and the 404 route this one.
const INDEX_ID = "index";
const NOT_FOUND_ID = "404";
const SITE = "https://getpurple.sh/";
// The ids that the landing page gives the app and its author.
const APP_ID = `${SITE}#app`;
const AUTHOR_ID = `${SITE}#author`;
// The picture a chat app or social site shows next to a link.
const CARD = {
    url: "https://raw.githubusercontent.com/erickochen/purple/master/assets/png/og-card.png",
    width: "2288",
    height: "1196",
    alt: "The Hosts tab of purple with a list of hosts and the details of one host",
};

function breadcrumbs(docsUrl: string, pageUrl: string, title: string) {
    const items = [{ name: "Docs", item: docsUrl }];
    if (pageUrl !== docsUrl) {
        items.push({ name: title, item: pageUrl });
    }
    return {
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        itemListElement: items.map((entry, index) => ({
            "@type": "ListItem",
            position: index + 1,
            name: entry.name,
            item: entry.item,
        })),
    };
}

export const onRequest = defineRouteMiddleware((context) => {
    const route = context.locals.starlightRoute;
    const { data } = route.entry;
    const id = route.entry.id || INDEX_ID;
    // The site build writes the one sitemap, so the built-in link goes.
    const kept = route.head.filter(
        (entry) => !(entry.tag === "link" && entry.attrs?.rel === "sitemap"),
    );
    route.head.length = 0;
    route.head.push(...kept);
    // The 404 page has no markdown copy and no address of its own.
    if (id === NOT_FOUND_ID) {
        return;
    }
    route.head.push({
        tag: "link",
        attrs: {
            rel: "alternate",
            type: "text/markdown",
            href: `${BASE}/${id}.md`,
        },
    });
    const docsUrl = new URL(`${BASE}/`, context.site).href;
    const pageUrl = id === INDEX_ID ? docsUrl : `${docsUrl}${id}/`;
    const article = {
        "@context": "https://schema.org",
        "@type": "TechArticle",
        headline: data.title,
        description: data.description,
        url: pageUrl,
        image: CARD.url,
        inLanguage: "en",
        ...(route.lastUpdated && {
            dateModified: route.lastUpdated.toISOString(),
        }),
        author: { "@type": "Person", "@id": AUTHOR_ID, name: "Eric Kochen" },
        about: {
            "@type": "SoftwareApplication",
            "@id": APP_ID,
            name: "purple",
            url: SITE,
        },
    };
    const card = {
        "og:image": CARD.url,
        "og:image:width": CARD.width,
        "og:image:height": CARD.height,
        "og:image:alt": CARD.alt,
    };
    for (const [property, content] of Object.entries(card)) {
        route.head.push({ tag: "meta", attrs: { property, content } });
    }
    route.head.push({
        tag: "meta",
        attrs: { name: "twitter:image", content: CARD.url },
    });
    for (const block of [breadcrumbs(docsUrl, pageUrl, data.title), article]) {
        route.head.push({
            tag: "script",
            attrs: { type: "application/ld+json" },
            content: JSON.stringify(block),
        });
    }
});
