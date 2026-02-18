#!/usr/bin/env bun

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

import { resolveShellRcTarget, shellLabel } from "./helpers/shell_rc.sh.ts";

const START_MARKER = "# >>> chell shell setup >>>";
const END_MARKER = "# <<< chell shell setup <<<";

const dryRun = Bun.argv.includes("--dry-run");
const rcTarget = resolveShellRcTarget();

mkdirSync(dirname(rcTarget.path), { recursive: true });

const existing = readFile(rcTarget.path);
const block = buildManagedBlock();
const updated = upsertManagedBlock(existing, block);

if (existing === updated) {
    console.log(
        `Sys Install // Shell RC // Already configured (file=${rcTarget.path},shell=${shellLabel(rcTarget)})`,
    );
    process.exit(0);
}

if (dryRun) {
    console.log(`Sys Install // Dry Run // Would update ${rcTarget.path}`);
    console.log(block);
    process.exit(0);
}

writeFileSync(rcTarget.path, updated, "utf8");

console.log(
    `Sys Install // Shell RC // Updated (file=${rcTarget.path},shell=${shellLabel(rcTarget)})`,
);
console.log(`Sys Install // Next // Run: source ${rcTarget.path}`);

function readFile(path: string): string {
    try {
        return readFileSync(path, "utf8");
    } catch {
        return "";
    }
}

function buildManagedBlock(): string {
    return [
        START_MARKER,
        "export CHELL_HOME=\"$HOME/.chell\"",
        "if [ -d \"$HOME/.local/bin\" ] && [[ \":$PATH:\" != *\":$HOME/.local/bin:\"* ]]; then",
        "  export PATH=\"$HOME/.local/bin:$PATH\"",
        "fi",
        "alias chell-list='chell list'",
        END_MARKER,
    ].join("\n");
}

function upsertManagedBlock(content: string, block: string): string {
    const escapedStart = escapeRegex(START_MARKER);
    const escapedEnd = escapeRegex(END_MARKER);
    const pattern = new RegExp(`${escapedStart}[\\s\\S]*?${escapedEnd}\\n*`, "m");

    if (pattern.test(content)) {
        return normalizeTrailingNewline(content.replace(pattern, `${block}\n`));
    }

    if (!content.trim()) {
        return `${block}\n`;
    }

    return `${normalizeTrailingNewline(content)}\n${block}\n`;
}

function normalizeTrailingNewline(value: string): string {
    return `${value.replace(/\s*$/, "")}\n`;
}

function escapeRegex(value: string): string {
    return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
