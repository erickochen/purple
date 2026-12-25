// The constants below are empty here. scripts/site/build.mjs fills them from
// the source files and writes the worker that deploys.
const INSTALL_SCRIPT = ``;

const LANDING_PAGE = ``;

// The short overview for language models. It links to the full reference.
const LLMS_TXT = ``;

// The full reference: every feature in one file.
const LLMS_FULL_TXT = ``;

// The two documents for language models, by path.
const LLMS_DOCS: Record<string, string> = {
  "/llms.txt": LLMS_TXT,
  "/llms-full.txt": LLMS_FULL_TXT,
};

// Data behind the interactive demo on the landing page.
const DEMO_JSON = ``;
const DEMO_HASH = ``;

// The landing page is the only page a search engine should list.
const SITEMAP =
  '<?xml version="1.0" encoding="UTF-8"?>\n' +
  '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' +
  "  <url><loc>https://getpurple.sh/</loc></url>\n" +
  "</urlset>\n";

// The answer on "/" depends on the user agent. Shared caches must not hand the
// page to curl. Browsers check back, so a release shows up right away.
const PER_CLIENT_CACHE = { "cache-control": "no-cache", vary: "User-Agent" };

async function handle(request: Request): Promise<Response> {
  const url = new URL(request.url);

  // Redirect purple-ssh.com → getpurple.sh
  const host = request.headers.get("host") || "";
  if (host === "purple-ssh.com" || host === "www.purple-ssh.com" || host === "www.getpurple.sh") {
    return Response.redirect(`https://getpurple.sh${url.pathname}${url.search}`, 301);
  }
  const llmsDoc = LLMS_DOCS[url.pathname];
  if (llmsDoc !== undefined) {
    return new Response(llmsDoc, {
      headers: {
        "content-type": "text/plain; charset=utf-8",
        "cache-control": "public, max-age=3600",
      },
    });
  }
  // Real robots.txt so AI crawlers and search bots get a parseable allow
  // policy (not the HTML page) and can discover llms.txt.
  if (url.pathname === "/robots.txt") {
    return new Response(
      "User-agent: *\nAllow: /\n\nSitemap: https://getpurple.sh/sitemap.xml\n\n# AI/LLM overview: https://getpurple.sh/llms.txt\n# Full reference: https://getpurple.sh/llms-full.txt\n",
      {
        headers: {
          "content-type": "text/plain; charset=utf-8",
          "cache-control": "public, max-age=3600",
        },
      },
    );
  }
  // The page asks for this file with a hash of its content in the query
  // string. Only a request that names this exact content may keep its copy,
  // so a cached copy never outlives the page that names it.
  if (url.pathname === "/demo.json") {
    const current = url.searchParams.get("v") === DEMO_HASH;
    return new Response(DEMO_JSON, {
      headers: {
        "content-type": "application/json; charset=utf-8",
        "cache-control": current ? "public, max-age=31536000, immutable" : "no-cache",
      },
    });
  }
  if (url.pathname === "/sitemap.xml") {
    return new Response(SITEMAP, {
      headers: {
        "content-type": "application/xml; charset=utf-8",
        "cache-control": "public, max-age=3600",
      },
    });
  }
  // The site is one page. Any other path is a real 404, so a mistyped
  // address is neither indexed as a copy of the page nor piped into a shell.
  if (url.pathname !== "/") {
    return new Response("404 Not Found. purple lives at https://getpurple.sh\n", {
      status: 404,
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }

  const ua = (request.headers.get("user-agent") || "").toLowerCase();
  const isCli =
    ua.startsWith("curl") ||
    ua.startsWith("wget") ||
    ua.startsWith("fetch") ||
    ua.startsWith("httpie");

  if (isCli) {
    return new Response(INSTALL_SCRIPT, {
      headers: {
        "content-type": "text/plain; charset=utf-8",
        ...PER_CLIENT_CACHE,
      },
    });
  }

  return new Response(LANDING_PAGE, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      ...PER_CLIENT_CACHE,
    },
  });
}

export default { fetch: handle };
