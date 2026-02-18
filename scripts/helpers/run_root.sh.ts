#!/usr/bin/env bun

import { dirname, join } from "node:path";
import { existsSync } from "node:fs";

export function findRepoRoot(startDir: string): string {
    let current = startDir;

    while (true) {
        if (existsSync(join(current, "Cargo.toml"))) {
            return current;
        }

        const parent = dirname(current);
        if (parent === current) {
            throw new Error(`Install // Could not find repo root from ${startDir}`);
        }

        current = parent;
    }
}
