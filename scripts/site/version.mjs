// Version and date values that every site source can use as placeholders.
import { readFileSync } from "node:fs";
import { join } from "node:path";

// The deploy passes the latest published release in PURPLE_RELEASE_VERSION,
// so the installer never points at a release that is still building.
const RELEASE_VERSION_PATTERN = /^\d+\.\d+\.\d+$/;

export function resolveVersion(repoRoot, env) {
    const fromRelease = env.PURPLE_RELEASE_VERSION;
    if (fromRelease !== undefined) {
        if (!RELEASE_VERSION_PATTERN.test(fromRelease)) {
            throw new Error(
                `PURPLE_RELEASE_VERSION must look like 1.2.3, got "${fromRelease}"`,
            );
        }
        return { version: fromRelease, source: "latest release" };
    }
    // Local previews and PR checks fall back to the [package] version line,
    // the only line-leading `version = "..."` in Cargo.toml.
    const cargo = readFileSync(join(repoRoot, "Cargo.toml"), "utf8");
    const versionMatch = cargo.match(/^version = "([^"]+)"/m);
    if (!versionMatch) {
        throw new Error("could not find package version in Cargo.toml");
    }
    return { version: versionMatch[1], source: "Cargo.toml" };
}

// Build date in UTC. The human form ("May 2026") feeds the llms status line.
export function sharedValues(repoRoot, env, now) {
    const { version, source } = resolveVersion(repoRoot, env);
    const isoDate = now.toISOString().slice(0, 10);
    const humanDate = now.toLocaleString("en-US", {
        month: "long",
        year: "numeric",
        timeZone: "UTC",
    });
    return {
        version,
        source,
        isoDate,
        values: {
            __VERSION__: version,
            __DATE_HUMAN__: humanDate,
            __DATE__: isoDate,
        },
    };
}
