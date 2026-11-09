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
interface; press `q` to exit.

JavaScript is disabled by default. Enable it explicitly for a session:

```sh
cargo run -p lynx-rust -- --javascript test/page-with-script.html
```

The current JavaScript bridge executes inline and external scripts with
QuickJS and permits title and document-text updates. It does not expose host
filesystem or process APIs.

## Validate

```sh
cargo fmt --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
