# Contributing to VeloRS

Thanks for considering contributing. This document covers how to get a development environment running, how the codebase is organized, and what we look for in a pull request.

## Table of Contents

- [Before You Start](#before-you-start)
- [Development Setup](#development-setup)
- [Workspace Layout](#workspace-layout)
- [Coding Conventions](#coding-conventions)
- [Testing](#testing)
- [Commit & PR Guidelines](#commit--pr-guidelines)
- [Review Process](#review-process)
- [Areas That Need Help](#areas-that-need-help)

## Before You Start

- For anything beyond a small fix (typo, obvious bug), open an issue or a Discussion thread first. It's a lot cheaper to align on approach before code is written than after.
- Check [ROADMAP.md](ROADMAP.md) — if a system is marked as actively being redesigned, a PR against it is more likely to conflict with in-flight work.
- Read [ARCHITECTURE.md](ARCHITECTURE.md) before touching cross-crate boundaries (networking, protocol translation, the ECS scheduler). Changes there have wide blast radius.

## Development Setup

Requirements:

- Rust 1.79 or later (`rustup show` to check your toolchain)
- A recent `cargo` (bundled with rustup)
- Optionally, a Bedrock client for manual testing against a local server

```bash
git clone https://github.com/EXBYPIXEL/VeloRS.git
cd velors
cargo build --workspace
cargo test --workspace
```

To run a local dev server with verbose logging:

```bash
cargo run -p velors-server -- --config examples/dev-server.toml --log-level debug
```

## Workspace Layout

```
crates/
├── velors-net/          # transport layer — see ARCHITECTURE.md before editing
├── velors-protocol/     # packet definitions + version translation
├── velors-world/        # chunks, storage, generation
├── velors-entity/       # ECS, physics, AI
├── velors-inventory/    # items, containers, transactions
├── velors-command/      # command graph
├── velors-plugin-api/   # plugin ABI + PMMP compatibility layer
└── velors-server/       # binary entrypoint
```

Each crate has its own `tests/` directory for unit and crate-level integration tests. Cross-crate integration tests (e.g. "a client connects, joins a world, breaks a block") live in the top-level `tests/` directory.

## Coding Conventions

- Run `cargo fmt` before committing; CI enforces formatting.
- Run `cargo clippy --workspace --all-targets` and address warnings; if a lint genuinely doesn't apply, use a scoped `#[allow(...)]` with a comment explaining why, not a blanket allow.
- Prefer explicit error types (`thiserror`-derived enums) over `anyhow` in library crates. `anyhow` is acceptable in `velors-server`'s top-level binary code.
- New systems in `velors-entity` must declare component access explicitly (see [ARCHITECTURE.md#ecs-scheduling-model](ARCHITECTURE.md#ecs-scheduling-model)) — do not reach for interior mutability (`RefCell`, `Mutex`) to work around the scheduler's conflict checks.
- Public API changes in `velors-plugin-api` require a note in `CHANGELOG.md` under "Unreleased" and, for breaking changes, a bump per the deprecation policy described in [docs/plugin-api.md](docs/plugin-api.md).

## Testing

- Unit tests live alongside the code they test (`#[cfg(test)] mod tests`).
- Protocol translation changes should include a round-trip test (`to_wire` then `from_wire` produces the original value) for the affected packet.
- Networking changes should be validated against the reliability-layer conformance suite in `crates/velors-net/tests/`, which simulates packet loss and reordering.
- World generation changes should include a fixed-seed snapshot test so unintended terrain changes are caught in review.

```bash
cargo test --workspace
cargo test -p velors-net --test reliability_conformance
```

## Commit & PR Guidelines

- Keep commits scoped to one logical change; it's fine to have several commits in a PR.
- PR titles should describe the change, not the ticket number (`Fix chunk save diffing off-by-one at region boundary`, not `Fix #482`).
- Fill out the PR template completely, including the "Testing performed" section — a description of manual testing is fine when automated coverage isn't practical (e.g. protocol changes validated against a real client).
- Link the related issue or Discussion thread if one exists.

## Review Process

- A maintainer will typically respond within a few days. Larger architectural changes may take longer to review carefully.
- CI must pass (formatting, clippy, full test suite) before a maintainer will do a substantive review.
- Be responsive to review comments; PRs with no activity for 30 days after a review request may be closed and can be reopened when you're ready to continue.

## Areas That Need Help

Good starting points for new contributors:

- Protocol translation coverage for less-common packets (see open issues labeled `protocol`)
- World generation structure placement (villages, ruins) — see issues labeled `worldgen`
- Documentation improvements, especially [docs/plugin-api.md](docs/plugin-api.md) examples
- Test coverage for the inventory transaction validator

Issues labeled `good-first-issue` are scoped specifically to be approachable without deep familiarity with the whole codebase.
