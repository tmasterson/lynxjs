# Rust terminal support matrix

The Rust implementation intentionally preserves the C implementation as the
default path. This matrix defines the browser-core parity target for the
opt-in `lynx-rust` executable.

| Target | Build | Non-interactive dump | Interactive terminal |
| --- | --- | --- | --- |
| Linux with ncurses-compatible terminal | Required | Required | Required |
| macOS with ncurses-compatible terminal | Supported by the Unix backend | Required | Supported |
| Modern Windows with a curses-compatible backend | Required in CI | Required | Release-gate validation |
| VMS, DOS, and OS/2 | Not in the Rust target | Use the C implementation | Use the C implementation |

The supported interaction model is character-cell rendering through
`pancurses`; graphical layout, CSS, canvas, media, workers, and other
non-terminal browser APIs are outside this parity target.

Core browser behavior covered by the Rust contract includes local files and
HTTP(S), redirects and final URL resolution, charset detection, cookies,
links, forms, GET/POST submission, history, reload, deterministic dump output,
and explicit errors for unsupported protocols. JavaScript remains opt-in and
cannot access host filesystem or process APIs.

Validation commands are:

```sh
cargo fmt --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --locked -p lynx-rust -- --dump test/quickbrown.html
```
