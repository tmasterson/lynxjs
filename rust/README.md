# Rust implementation

The `rust/` workspace is the parallel Rust implementation of Lynx. The
existing C/autoconf executable remains the default implementation while this
version builds compatibility coverage.

## Run

```sh
cargo run -p lynx-rust -- --dump test/quickbrown.html
cargo run -p lynx-rust -- test/quickbrown.html
```

The first command prints a rendered document. The second opens the pancurses
interface; use the arrow keys and Enter to follow links, `s` to submit the
first form, `e` to edit its first text-like control, `r` to reload, `b` to go
back, `f` to go forward, and `q` to exit. The form editor uses Enter to save,
Ctrl-U to clear, and Esc to cancel.

JavaScript is disabled by default. Enable it explicitly for a session:

```sh
cargo run -p lynx-rust -- --javascript test/page-with-script.html
```

The current JavaScript bridge executes inline and external scripts with
QuickJS and permits title and document-text updates. It does not expose host
filesystem or process APIs.

Configuration precedence is site config (`lynx.cfg` or `--config PATH`), user
config (`~/.lynxrc` or `--user-config PATH`), `LYNX_RUST_JAVASCRIPT`, then
`--javascript` or `--no-javascript`. User configuration accepts
`javascript=on` or `javascript=off`; site configuration accepts
`JAVASCRIPT:TRUE` or `JAVASCRIPT:FALSE`.

HTTP cookies persist for the lifetime of a `lynx-rust` process. Persistent
cookie storage is not implemented yet.

HTTP(S) redirects are followed, and the final response URL becomes the base
for relative links, form actions, and reloads.

## Validate

```sh
cargo fmt --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
