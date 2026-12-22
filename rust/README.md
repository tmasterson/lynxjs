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
interface. Its primary navigation bindings match the original Lynx: Up/Down
move between links, Left goes back, Right or Enter activates the selected link
or form control, `u` goes back, Ctrl-V goes forward, Ctrl-S reloads, and `q`
exits. `[` and `]` move form focus, Space toggles a checkbox or cycles a
select value, and `e` edits focused text or textarea fields. Submitting a
focused submit button includes that button's name/value. The form editor uses
Enter to save, Ctrl-U to clear, and Esc to cancel.

JavaScript is disabled by default. Enable it explicitly for a session:

```sh
cargo run -p lynx-rust -- --javascript test/page-with-script.html
```

External HTTP(S) scripts remain blocked by default. Allow them explicitly only
when needed; they must still be same-origin with the current document:

```sh
cargo run -p lynx-rust -- --javascript --javascript-network URL_OR_PATH
```

The current JavaScript bridge executes inline and external scripts with
QuickJS and permits title and document-text updates. It does not expose host
filesystem or process APIs. Each script evaluation is limited to 250 ms and
the configured QuickJS memory limit; timeouts are reported as browser errors.
Only classic JavaScript MIME types are executed; module and data scripts are
currently ignored. Deferred external scripts run after immediate scripts in
document order; async scripts remain inert until asynchronous execution is
implemented.
With JavaScript enabled, following a `javascript:` link executes it without a
network request or history entry. A string completion replaces terminal
content; other completions retain document mutations. Document scripts run
only for initial loads, navigations, form submissions, and reloads, not when
editing controls or revisiting cached history.

The terminal text extractor renders body text with paragraph, heading, list,
line-break, and table-row boundaries; list items use `*` markers and images
show their alternative text. It excludes title, script, style, and template
content. Script source remains available to QuickJS when JavaScript is enabled.

Configuration precedence is site config (`lynx.cfg` or `--config PATH`), user
config (`~/.lynxrc` or `--user-config PATH`), environment, then CLI flags.
JavaScript accepts `JAVASCRIPT:TRUE`/`FALSE`, `javascript=on`/`off`, or
`LYNX_RUST_JAVASCRIPT`; network scripts use the matching
`JAVASCRIPT_NETWORK`, `javascript_network`, and
`LYNX_RUST_JAVASCRIPT_NETWORK` settings, with `--javascript-network` as the
final override.

HTTP cookies persist for the lifetime of a `lynx-rust` process. To retain
persistent cookies across launches, explicitly provide a JSON storage path:

```sh
cargo run -p lynx-rust -- --cookie-file cookies.json test/quickbrown.html
```

Session cookies are intentionally not retained across launches.

HTTP(S) redirects are followed, and the final response URL becomes the base
for relative links, form actions, and reloads.

Document bytes are decoded using a byte-order mark first, then an HTTP
`Content-Type` charset or HTML meta charset, with UTF-8 as the fallback.

## Validate

```sh
cargo fmt --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets -- -D warnings
cargo run --locked -p lynx-rust -- --dump test/quickbrown.html
```

The same checks run on Linux in `.github/workflows/rust.yml`; Windows builds
and tests are a required cross-platform CI job. Licensing and release notice
requirements for the Rust dependencies, including QuickJS, are documented in
`docs/rust-dependency-notices.md`.
