# Rust release acceptance matrix

This matrix is the release checklist for the opt-in Rust executable. The C
implementation remains the default until every required row is green.

| Area | Acceptance requirement | CI/evidence |
| --- | --- | --- |
| Linux build | Locked workspace build succeeds | `cargo build --workspace --locked` |
| Linux correctness | All workspace tests pass | `cargo test --workspace --locked` |
| Linux quality | Formatting and Clippy are clean | `cargo fmt --check`; `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Windows build | Modern Windows workspace build and tests pass | Required Windows CI job |
| Windows quality | Windows formatting, Clippy, and dump checks pass | Required Windows CI job |
| Deterministic output | `--dump` renders the quickbrown fixture successfully | Linux and Windows CI |
| Terminal behavior | Navigation, forms, editing, reload/history, and quit flows match the documented bindings | Terminal compatibility tests and matrix |
| JavaScript | Supported APIs, event-loop ordering, storage, request policy, and limits pass | `lynx-js` and `lynx-rust` tests |
| Security defaults | JavaScript opt-in, host access denied, same-origin request policy enforced | Runtime policy tests |
| Dependencies | Locked graph and QuickJS/dependency notices are archived | `cargo tree --workspace --locked`; dependency notices |
| Migration | Opt-in commands and accepted C/Rust differences are documented | `docs/rust-migration.md` |

## Accepted differences

The Rust implementation intentionally differs from the legacy C executable in
these documented areas:

- It supports only local files and HTTP(S) during the initial release.
- It renders a deterministic structural text model rather than reproducing
  every legacy terminal layout quirk.
- JavaScript is opt-in and sandboxed; host filesystem/process execution is not
  inherited from legacy external-command behavior.
- Graphical and non-terminal APIs such as CSS layout, canvas, media, workers,
  and WebSockets are unsupported.
- VMS, DOS, and OS/2 remain on the C implementation.

Any additional deterministic difference must be added here and covered by a
focused regression test before release.
