# Security Policy

## Supported Versions

VeloRS is pre-1.0 and moving quickly; security fixes are made against the latest released minor version and, where practical, backported to the previous minor version.

| Version | Supported |
|---|---|
| 0.1.x (latest) | ✅ |
| < 0.1 (pre-release / nightly builds) | ⚠️ best-effort only |

## Reporting a Vulnerability

**Please do not open a public issue for security-sensitive reports.** Public issues are appropriate for gameplay bugs, crashes, and feature requests, but a networking or memory-safety vulnerability disclosed publicly before a fix is available puts every running server at risk.

Instead:

1. Use GitHub's private vulnerability reporting: **Security → Advisories → Report a vulnerability** on this repository.
2. If that isn't accessible to you, email **security@velors.dev** with a description of the issue, affected version(s), and reproduction steps if available.

Please include, where possible:

- The crate(s) and code path involved (e.g. `velors-net` packet reassembly, `velors-inventory` transaction validation)
- Steps to reproduce, or a minimal proof-of-concept
- The potential impact as you understand it (crash, memory corruption, authentication bypass, etc.)

## What to Expect

- Acknowledgement of your report within 5 business days.
- An initial assessment (severity, affected versions) within 10 business days.
- We'll keep you updated as a fix is developed. We ask that you hold off on public disclosure until a patched release is available, or 90 days from initial report, whichever comes first — we're happy to discuss this timeline case by case if there's a reason to move faster or slower.
- Credit in the release notes and security advisory, unless you'd prefer to remain anonymous.

## Scope

In scope:

- The `velors-net`, `velors-protocol`, `velors-world`, `velors-entity`, `velors-inventory`, `velors-command`, and `velors-plugin-api` crates in this repository.
- The `velors-server` binary entrypoint and its default configuration.

Out of scope:

- Vulnerabilities in third-party plugins not maintained by this project.
- Denial of service that requires an attacker to already have operator-level server access or filesystem access to the host.
- Issues that only reproduce on unsupported/EOL versions.

## Security-Relevant Design Notes

For context when assessing a potential report:

- Inventory transactions are validated server-side before being applied; a client cannot directly write authoritative inventory state (see [ARCHITECTURE.md](ARCHITECTURE.md#error-handling-philosophy)).
- Packet decoding in `velors-net` and `velors-protocol` is fuzz-tested against malformed and truncated input as part of CI.
- The plugin ABI boundary (see [ARCHITECTURE.md](ARCHITECTURE.md#plugin-abi-boundary)) is intentionally narrow, but a loaded native plugin runs with the same process privileges as the server — plugin sandboxing is not currently implemented, and this is a known limitation rather than an oversight (tracked in [ROADMAP.md](ROADMAP.md)).
