#!/usr/bin/env bun

import { existsSync } from "node:fs";
import { dirname, join } from "node:path";

export type ShellKind = "zsh" | "bash";

export type ShellRcTarget = {
    shell: ShellKind;
    path: string;
};

export function resolveShellRcTarget(): ShellRcTarget {
    const home = resolveHomeDirectory();
    const preferred = detectPreferredShell();

    for (const candidate of rcCandidatesFor(preferred, home)) {
        if (existsSync(candidate)) {
            return { shell: preferred, path: candidate };
        }
    }

    const fallback: ShellKind = preferred === "zsh" ? "bash" : "zsh";
    for (const candidate of rcCandidatesFor(fallback, home)) {
        if (existsSync(candidate)) {
            return { shell: fallback, path: candidate };
        }
    }

    const defaultPath = rcCandidatesFor(preferred, home)[0];
    return { shell: preferred, path: defaultPath };
}

export function resolveHomeDirectory(): string {
    const home = Bun.env.HOME;
    if (!home) {
        throw new Error("Sys Install // HOME is not set");
    }
    return home;
}

export function rcCandidatesFor(shell: ShellKind, home: string): string[] {
    if (shell === "zsh") {
        return [join(home, ".zshrc")];
    }

    return [join(home, ".bashrc"), join(home, ".bash_profile")];
}

function detectPreferredShell(): ShellKind {
    const shell = (Bun.env.SHELL ?? "").toLowerCase();
    if (shell.includes("zsh")) {
        return "zsh";
    }
    return "bash";
}

export function shellLabel(target: ShellRcTarget): string {
    return `${target.shell} (${dirname(target.path)})`;
}
