import { defineCollection } from "astro:content";
import { z } from "astro/zod";
import { docsLoader } from "@astrojs/starlight/loaders";
import { docsSchema } from "@astrojs/starlight/schema";

// A search result shows about this many characters before it cuts off.
const DESCRIPTION_MAX_CHARS = 160;
// Shorter than this says too little to choose the page from a result list.
const DESCRIPTION_MIN_CHARS = 50;

export const collections = {
    docs: defineCollection({
        loader: docsLoader(),
        schema: docsSchema({
            extend: z.object({
                description: z
                    .string()
                    .min(DESCRIPTION_MIN_CHARS)
                    .max(DESCRIPTION_MAX_CHARS),
                // The kind of page. Starlight's `template` sets the layout.
                pageType: z.enum([
                    "splash",
                    "plain",
                    "feature",
                    "provider",
                    "troubleshooting",
                    "reference",
                ]),
            }),
        }),
    }),
};
