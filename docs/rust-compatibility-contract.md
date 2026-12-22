# Rust compatibility contract

This document defines the first acceptance boundary for `lynx-rust`. The C
implementation remains the default until the required behavior is covered by
tests and the release gates in `rust-rewrite-plan.md` pass.

## Platform and terminal support

| Area | Initial contract |
| --- | --- |
| Unix | Required build and test platform. |
| Windows | Modern Windows is required to build; interactive terminal coverage is a release gate. |
| VMS, DOS, OS/2 | Out of scope for the initial Rust release; the C implementation remains the supported path. |
| Terminal model | Character-cell rendering and keyboard interaction; no graphical browser APIs are required. |
| Terminal backend | A common curses-compatible Rust interface, with Unix and Windows backends selected by the platform. |
| Non-interactive mode | `--dump URL_OR_PATH` must produce deterministic rendered document text for golden tests. |

## Behavior inventory

| Subsystem | Rust contract | Current coverage |
| --- | --- | --- |
| CLI and configuration | Site config, user config, environment, then CLI overrides; JavaScript is opt-in. | Unit and command-path tests |
| URL and protocols | Local files and HTTP(S), relative URLs, redirects, and final-URL bases; unsupported schemes fail explicitly. | Browser regression tests |
| HTML and rendering | Structural visible-body extraction with block boundaries, links, forms, lists, images, malformed-input tolerance, and charset decoding. | Parser tests and golden tests |
| Forms | Text, textarea, select, checkbox, hidden, and submit controls; successful-field GET/POST serialization. | Browser/session tests |
| Navigation | Follow, back, forward, reload, and history-preserving document replacement. | Browser/session tests |
| Cookies | In-memory session cookies; optional JSON persistence with `--cookie-file`. | Local HTTP regression tests |
| Downloads and printing | Not yet in the initial Rust contract. | Explicitly deferred |
| External execution | No JavaScript filesystem or process access; network scripts require explicit opt-in and same-origin checks. | Runtime tests |

Every compatibility defect added during parity work should add or update a
focused regression case and, where output is deterministic, a golden file.

## JavaScript contract

The initial JavaScript target is QuickJS ECMAScript behavior exposed through a
browser-owned API. The following are required before JavaScript is considered
conformant:

- Per-document runtime contexts with bounded time, memory, and stack usage.
- Inline classic scripts, same-origin external classic scripts, deferred
  execution order, and `javascript:` URLs.
- DOM/document text and title mutation reflected in terminal output.
- Events, timers, microtasks, navigation cancellation, and deterministic
  teardown.
- Origin-scoped cookies and storage, plus browser-mediated fetch/XHR.
- Visible errors for blocked scripts, denied capabilities, and resource limits.

JavaScript is disabled by default. Network scripts remain disabled unless the
user explicitly enables them. Modules, data scripts, async execution, workers,
WebSockets, CSS layout, canvas, media, and other graphical or process-hosting
APIs are not part of the current conformance target until their semantics are
specified and tested.

## Golden-output policy

Golden tests invoke the same `--dump` rendering path used by users, but load
fixtures through the browser crate so failures identify the document model
without requiring an interactive terminal. Golden files contain the expected
`Document::text` value and may end with one newline for readability.

The initial corpus covers:

- `test/bad-html.html`: malformed and unterminated elements.
- `test/page-with-script.html`: script source is excluded from output while
  ordinary document text remains visible when JavaScript is not enabled.

Charset decoding is covered by focused browser regression tests for CP-1252,
Latin-1, and byte-order-mark precedence.

Future parity work should add representative links, forms, navigation,
configuration precedence, URL resolution, and security-policy cases.
