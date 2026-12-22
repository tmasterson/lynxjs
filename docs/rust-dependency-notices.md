# Rust dependency notices

The Rust workspace is distributed under the GNU General Public License,
version 2 only, as declared in the workspace manifest and `COPYING`. The
dependencies below are direct runtime or build dependencies of the workspace.
Their licenses are recorded here for release review; `Cargo.lock` is the
authoritative version list.

| Dependency | License | Purpose |
| --- | --- | --- |
| `clap` | MIT OR Apache-2.0 | Command-line parsing |
| `cookie_store` | MIT | HTTP cookie storage |
| `encoding_rs` | Apache-2.0 | Character-set decoding |
| `pancurses` | MIT | Curses-compatible terminal UI |
| `reqwest` | MIT OR Apache-2.0 | HTTP(S) transport |
| `reqwest_cookie_store` | MIT | Reqwest cookie integration |
| `rquickjs` / `rquickjs-sys` | MIT | Rust bindings and FFI for QuickJS |
| QuickJS source bundled by `rquickjs-sys` | MIT | Embedded JavaScript engine |
| `scraper` | MIT | HTML parsing and extraction |
| `serde` / `serde_json` | MIT OR Apache-2.0 | Configuration and cookie serialization |
| `thiserror` | MIT OR Apache-2.0 | Typed error definitions |
| `url` | MIT OR Apache-2.0 | URL parsing and resolution |

Transitive dependencies are resolved through Cargo and must retain their
upstream license and copyright notices. Before a binary release, generate and
ship a complete transitive dependency report from the locked dependency graph;
this document records the direct dependency policy and the required QuickJS
notice rather than duplicating generated registry metadata.

The reproducible graph check used by CI is:

```sh
cargo tree --workspace --locked --depth 1
```

For a release artifact, run `cargo tree --workspace --locked` without the
depth limit and archive the output with the binary's source and license
bundle.

The `rquickjs` and QuickJS notices are required even though JavaScript is
opt-in, because the engine is linked into the `lynx-rust` executable.
