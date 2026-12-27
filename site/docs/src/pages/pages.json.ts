// Lists every page for the site build: id, heading, description, source
// and page type.
import type { APIRoute } from "astro";
import { getCollection } from "astro:content";

export const prerender = true;

export const GET: APIRoute = async () => {
    const docs = await getCollection("docs", (doc) => !doc.data.draft);
    const pages = docs.map((doc) => ({
        id: doc.id,
        title: doc.data.hero?.title || doc.data.title,
        description: doc.data.description,
        source: doc.filePath ?? "",
        pageType: doc.data.pageType,
    }));
    return new Response(JSON.stringify(pages));
};
