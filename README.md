# chell

Lightweight Rust CLI for managing SSH port forwarding sessions in persistent tmux sessions.

## What it does

- Spawns SSH forwards in background tmux sessions and immediately returns to shell.
- Uses a tinyverse-style full-screen picker for host/port selection with filter typing.
- Tracks run history in `~/.chell/history.toml`.
- Stores known hosts, port templates, and preferences in `~/.chell/config.toml`.
- Reads host aliases from `~/.ssh/config` when present.
- Lets you list active forwards, inspect history, and kill one/all sessions.

## Session model

- Each spawned forward runs as a tmux session with a `chell-fwd` prefix.
- `chell list` shows active sessions.
- `chell list --all` includes historical runs from TOML history.

## Quick start

```bash
cargo run -- config init
cargo run -- hosts add --name db --host user@bastion.example.com
cargo run -- templates add --name app --ports 5432,6379,8080:80
cargo run -- spawn
cargo run -- list
```

## Commands

```bash
chell spawn [--host user@host] [--ports 5432,15432:5432] [--template name] [--name label]
chell list [--all]
chell kill --all
chell kill <session-or-run-id>

chell hosts list
chell hosts add --name work --host user@jump-box
chell hosts remove work

chell templates list
chell templates add --name db --ports 5432,15432:5432,8080:80:service.internal
chell templates remove db

chell config init
chell config show

# optional global output format
chell --format auto hosts list
chell --format pretty list
chell --format table config show
```

`--format` supports:

- `auto` (default): pretty cards when attached to a TTY, table output otherwise
- `pretty`: card/panel rendering
- `table`: plain table output

## Port format

- `5432` -> local 5432 to remote `127.0.0.1:5432`
- `15432:5432` -> local 15432 to remote `127.0.0.1:5432`
- `15432:5432:db.internal` -> local 15432 to remote `db.internal:5432`

## Bun install scripts

Minimal setup scripts modeled after your lightweight pattern:

- `bun scripts/install.sh.ts`
  - Builds release binary with Cargo.
  - Installs binary to `~/.local/bin/chell`.
  - Runs shell RC update unless `--no-rc` is passed.
- `bun scripts/sys_install.sh.ts`
  - Safely upserts a managed block in `.zshrc`/`.bashrc`.
  - Exports `CHELL_HOME` and ensures `~/.local/bin` is on `PATH`.
  - Idempotent and supports `--dry-run`.

Also available via npm-style script names:

```bash
bun run install:local
bun run sys-install
```

## Requirements

- `tmux`
- `ssh`
- Rust toolchain (for build)
- Bun (only for the helper install scripts)
