#!/usr/bin/env bun

import { chmodSync, copyFileSync, existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";

import { findRepoRoot } from "./helpers/run_root.sh.ts";

const dryRun = Bun.argv.includes("--dry-run");
const skipRc = Bun.argv.includes("--no-rc");

const repoRoot = findRepoRoot(import.meta.dir);
const home = Bun.env.HOME;

if (!home) {
    throw new Error("Install // HOME is not set");
}

const binDir = join(home, ".local", "bin");
const releaseBinary = join(repoRoot, "target", "release", "chell");
const installBinary = join(binDir, "chell");

await runStep("Build release binary", ["cargo", "build", "--release"], repoRoot, dryRun);

if (!dryRun) {
    mkdirSync(binDir, { recursive: true });
}

if (!dryRun) {
    if (!existsSync(releaseBinary)) {
        throw new Error(`Install // Missing release binary at ${releaseBinary}`);
    }
    copyFileSync(releaseBinary, installBinary);
    chmodSync(installBinary, 0o755);
}

console.log(`Install // Binary // ${installBinary}`);

if (!skipRc) {
    await runStep("Update shell rc", ["bun", "scripts/sys_install.sh.ts"], repoRoot, dryRun);
}

console.log("Install // Done // Run `chell --help`");

async function runStep(name: string, command: string[], cwd: string, dryRunMode: boolean): Promise<void> {
    console.log(`Install // Step // ${name}`);
    if (dryRunMode) {
        console.log(`Install // Dry Run // ${command.join(" ")}`);
        return;
    }

    const proc = Bun.spawn({
        cmd: command,
        cwd,
        stdout: "inherit",
        stderr: "inherit",
    });
    const exitCode = await proc.exited;
    if (exitCode !== 0) {
        throw new Error(`Install // Failed // ${name} (exit=${exitCode})`);
    }
}
