import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { CORE_APP_REMEDIATIONS, CORE_APP_SETTINGS, RUST_APP_SCREENS } from "@moss/shared";

interface Manifest {
  id: string;
  settings?: Array<{ path: string }>;
  screens?: Record<string, string>;
  features?: Array<{ remediations?: Array<{ path?: string }> }>;
}

function manifestsAt(folder: string): Manifest[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return manifestsAt(path);
    return entry.name === "moss.module.json"
      ? [JSON.parse(readFileSync(path, "utf8")) as Manifest]
      : [];
  });
}

const manifests = manifestsAt("modules");

describe("Rust module settings ownership", () => {
  it("gives every settings URL exactly one module owner", () => {
    const owners = new Map<string, Set<string>>();
    for (const manifest of manifests) {
      for (const { path } of manifest.settings ?? []) {
        const ids = owners.get(path) ?? new Set<string>();
        ids.add(manifest.id);
        owners.set(path, ids);
      }
    }
    expect(owners.size).toBeGreaterThan(0);
    for (const [path, ids] of owners) {
      expect([...ids], `Settings path ${path} has multiple module owners`).toHaveLength(1);
    }
  });

  it.each([
    ["notes", "ui/index.html"],
    ["connectors", "ui/settings.html"]
  ])("resolves the %s button to its own screen", (id, screen) => {
    const module = manifests.find((manifest) => manifest.id === id)!;
    const path = module.settings![0]!.path;
    // A unique owner makes resolution independent of catalog ordering.
    const owners = manifests
      .filter((manifest) => manifest.settings?.some((setting) => setting.path === path))
      .map((manifest) => manifest.id);
    expect(owners).toEqual([id]);
    expect(module.screens?.[path]).toBe(screen);
  });

  it("keeps Notes app-map remedies on its folder settings screen", () => {
    const notes = manifests.find((manifest) => manifest.id === "notes")!;
    expect(notes.settings?.[0]?.path).toBe("/settings/notes");
    const remedies = notes.features?.flatMap((feature) => feature.remediations ?? []) ?? [];
    expect(remedies.some((remedy) => remedy.path === "/settings/notes")).toBe(true);
    expect(remedies.some((remedy) => remedy.path === "/settings/connections")).toBe(false);
  });

  it("never sends people to the old /settings?section=connections address", () => {
    const stale: string[] = [];
    const walk = (folder: string) => {
      for (const entry of readdirSync(folder, { withFileTypes: true })) {
        const path = join(folder, entry.name);
        if (entry.isDirectory()) {
          if (entry.name !== "node_modules" && entry.name !== "target") walk(path);
        } else if (/\.(json|mjs|js|html|rs)$/.test(entry.name)) {
          if (readFileSync(path, "utf8").includes("/settings?section=connections")) {
            stale.push(path);
          }
        }
      }
    };
    walk("modules");
    expect(stale, "Connections lives at /settings/connections").toEqual([]);
  });

  it("declares the Connections page where the connectors module owns it", () => {
    const connectors = manifests.find((manifest) => manifest.id === "connectors")!;
    expect(connectors.settings?.map((setting) => setting.path)).toContain("/settings/connections");
  });

  it("never points a module or the Rust app map at the old /settings?section= addresses", () => {
    const stale: string[] = [];
    const walk = (folder: string) => {
      for (const entry of readdirSync(folder, { withFileTypes: true })) {
        const path = join(folder, entry.name);
        if (entry.isDirectory()) {
          if (entry.name !== "node_modules" && entry.name !== "target") walk(path);
        } else if (/\.(json|mjs|js|html|rs)$/.test(entry.name) && !entry.name.includes("test")) {
          const text = readFileSync(path, "utf8");
          // Commitments and Goals declare a cog with no page in the Rust app; left as they were.
          if (/\/settings\?section=(?!modules&module=(commitments|goals))/.test(text)) {
            stale.push(path);
          }
        }
      }
    };
    walk("modules");
    expect(stale, "Rust Settings pages live at /settings/<name>").toEqual([]);

    const staleRustScreens = RUST_APP_SCREENS.filter((s) =>
      s.path.includes("/settings?section=")
    ).map((s) => `${s.id}: ${s.path}`);
    expect(staleRustScreens, "Rust app-map screens must use /settings/<name>").toEqual([]);

    const staleRustRemedies = CORE_APP_REMEDIATIONS.filter(
      (r) => r.runtime === "rust" && r.path?.includes("/settings?section=")
    ).map((r) => `${r.id}: ${r.path}`);
    expect(staleRustRemedies, "Rust app-map remediations must use /settings/<name>").toEqual([]);

    const legacyConnections = CORE_APP_SETTINGS.filter(
      (s) => s.path === "/settings?section=connections"
    );
    expect(legacyConnections.length).toBeGreaterThan(0);
    for (const entry of legacyConnections) {
      expect(
        entry.description,
        `Legacy TypeScript entry ${entry.id} must point Rust chat to /settings/connections`
      ).toContain(
        "Old TypeScript app only; in the Rust app Connections is at /settings/connections."
      );
    }
  });
});
