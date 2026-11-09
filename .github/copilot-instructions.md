# Lynx repository instructions

## Build, test, and lint

- This is an autoconf C project. On Unix, configure from the repository root, then build:
  ```sh
  ./configure
  make
  ```
  `configure` generates the root and subdirectory makefiles, `lynx_cfg.h`, and (when enabled) `po/makefile`. Use `make distclean` to remove those generated files before changing cached configure options; `configure` does not override values retained in `config.cache`.
- The full build recursively builds `WWW/Library/Implementation/libwww.a`, generated charset tables in `src/chrtrans`, and then the `src/lynx` executable. Use `make clean` for compiled objects and `make distclean` for generated configuration/build files.
- There is no automated test-suite target. `test/` contains manual HTML and encoding regression fixtures. The focused executable test is the date parser:
  ```sh
  make -C src test_mktime
  ./src/test_mktime
  ```
  It prints each test date and flags mismatched timestamps with `****`.
- If `configure` finds a lint program, run `make lint`; it writes `lint.lynx`, `lint.libwww`, and `lint.chrtrans` at the build root. Check C formatting without modifying files with:
  ```sh
  scripts/indent.sh -n src/path/to/file.c
  ```
  Run `scripts/indent.sh src/path/to/file.c` only when intentionally applying the project's configured `indent` style.
- The parallel Rust implementation is a Cargo workspace. Validate it with:
  ```sh
  cargo fmt --check
  cargo test --workspace
  cargo clippy --workspace --all-targets -- -D warnings
  cargo run -p lynx-rust -- --dump test/quickbrown.html
  ```
  It is an opt-in replacement under `rust/`; do not remove or alter the C/autoconf build path while adding Rust behavior.

## Architecture

- `src/` is the Lynx application layer. `LYMain.c` performs platform setup, command-line parsing, system configuration loading, user `.lynxrc` loading, MIME initialization, and enters `mainloop()` in `LYMainLoop.c`. `GridText.c` holds the rendered document model, while `HTML.c`, `LYCharUtils.c`, `LYCurses.c`, and the `LY*` feature modules implement parsing/rendering, character conversion, terminal UI, and application features.
- `WWW/Library/Implementation/` is the bundled libwww transport and document-processing library. It exposes protocol descriptors and dispatch in `HTAccess.c`; the application registers its internal `LY*` protocols in `LYMain.c`. Keep networking/protocol plumbing in this library boundary and Lynx interaction/UI behavior in `src/`.
- `rust/` is a parallel replacement organized as `lynx-core` (shared state/configuration), `lynx-browser` (fetching and HTML extraction), `lynx-terminal` (pancurses UI), `lynx-js` (QuickJS through `rquickjs`), and the `lynx-rust` executable. It must retain the character-cell interaction model while it reaches parity with the C implementation.
- Runtime behavior is layered: compile-time capabilities come from `configure` and `userdefs.h`; site settings are parsed from `lynx.cfg` by `LYReadCFG.c`; per-user options are read from `.lynxrc` by `LYrcFile.c`; command-line options are processed in stages by `LYMain.c`. `lynx.cfg` directives use `NAME:value` with no space around the colon and may include other configs with an allowed-setting restriction.
- Character-conversion tables are generated: edit `src/chrtrans/*.tbl`, not generated `*_uni.h` files. The `makeuctb` host tool generates those headers during the `src/chrtrans` build.

## Repository conventions

- Preserve the broad portability matrix. Feature and platform behavior is commonly guarded by configure-derived macros such as `USE_*`, `DISABLE_*`, `VMS`, `DOSPATH`, and screen-library flags; add code under the same capability guard as its existing call sites rather than assuming Unix/curses behavior.
- Use the project's allocation and string helpers from `HTUtils.h`/`LYStrings.h`: `typeMalloc`/`typecalloc` and `StrAllocCopy`/`StrAllocCat`; release owned pointers with `FREE`, which also nulls them. Use `UCH()` when passing possibly signed bytes to `<ctype.h>` functions.
- User-visible strings are localized with `gettext()` at use sites and `N_()` for deferred translation. Update `po/lynx.pot` and affected `po/*.po` files when changing translatable text.
- Use `CTRACE((tfp, ...))` for diagnostic tracing so it follows Lynx's `-trace`/`LYNX_TRACE` controls. Follow the established C formatting: tabs for indentation, 80-column formatting, braces on the control line, and function-call names without a following space.
