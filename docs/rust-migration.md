# Migrating to `lynx-rust`

The C/autoconf executable remains Lynx's default implementation. The Rust
browser is an opt-in parallel implementation while compatibility and platform
gates are completed.

## Try the Rust implementation

From the repository root:

```sh
cargo run --locked -p lynx-rust -- --dump URL_OR_PATH
cargo run --locked -p lynx-rust -- URL_OR_PATH
```

Use `--dump` for deterministic, non-interactive output. The interactive
terminal uses the original Lynx navigation conventions: arrow keys navigate
links, Left goes back, Right or Enter activates, Ctrl-V goes forward, Ctrl-S
reloads, and `q` exits.

JavaScript is disabled by default. Enable it explicitly:

```sh
cargo run --locked -p lynx-rust -- --javascript URL_OR_PATH
```

Network scripts and mediated Fetch/XHR require the separate
`--javascript-network` opt-in. The Rust executable does not expose host
filesystem, process, or graphical browser APIs.

## Behavior and rollout

The Rust path supports local files and HTTP(S), redirects, charset decoding,
cookies, links, forms, history, reload, deterministic terminal rendering,
and the documented JavaScript compatibility surface. Unsupported protocols
and legacy platforms remain on the C implementation.

Keep the C executable as the production/default path until the acceptance
matrix in `docs/rust-release-acceptance.md` is satisfied on the target
platforms. During migration, compare deterministic `--dump` output for
representative fixtures and record any intentional difference before changing
the default.

## Validation

```sh
cargo fmt --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```
