# Rust rewrite with JavaScript support

## Problem and proposed approach

Replace the legacy C/autoconf Lynx application with a Rust implementation that
retains its character-cell terminal interface and adds embedded JavaScript
execution. Build the new application in parallel with the C version until
behavioral parity is demonstrated, rather than attempting an in-place language
conversion. The initial Rust target is Unix and modern Windows; VMS, DOS, and
OS/2 are out of scope unless added in a later phase.

The target architecture should isolate terminal rendering, browser
state/navigation, fetching, HTML-to-terminal document construction,
configuration, and JavaScript host bindings behind Rust traits. Embed QuickJS
through `rquickjs`, keep scripts opt-in by default, and sandbox host
capabilities. The browser-facing JavaScript surface will be broad: document/DOM
mutation, event handling, timers, storage, fetch, form integration,
inline/external scripts, and `javascript:` URLs. Direct host filesystem and
process access remain prohibited; network access must be mediated by the
browser's origin and request policy.

## Current-state findings

- The existing application is GPL-2.0-only C, built with autoconf/make. It
  supports Unix, VMS, DOS/Windows, and OS/2 via separate build paths.
- `LYMain.c` performs startup, staged argument processing, system configuration
  (`lynx.cfg`), user configuration (`.lynxrc`), MIME setup, and enters
  `LYMainLoop.c`.
- The terminal UI is primarily `LYCurses.c`; rendered documents and form state
  are represented in `GridText.c`; `HTML.c` parses HTML into that
  representation; `LYForms.c` handles interactive form behavior.
- `WWW/Library/Implementation` supplies fetching, protocol dispatch, and
  stream/document-processing plumbing. `LYGetFile.c` coordinates navigation and
  loading from the application side.
- HTML `<script>` is tokenized as script content but is not executed. There is
  no JavaScript runtime, DOM, or browser-web-API layer.
- Test coverage is manual HTML/charset fixtures under `test/`, plus a focused
  date-parser executable. A Rust rewrite must first establish a machine-runnable
  compatibility/regression suite.

## Confirmed decisions

- **Platforms:** Unix and modern Windows for the initial Rust release.
- **Migration:** Parallel implementation; the C binary remains the default
  until acceptance gates pass.
- **Engine:** QuickJS through `rquickjs`; track both the QuickJS and binding
  licenses/notices as shipped dependencies.
- **JavaScript scope:** Broad browser-like API, including DOM mutation, events,
  timers, storage, mediated fetch, forms, inline/external scripts, and
  `javascript:` URLs.
- **Security default:** Network scripts are disabled until explicitly enabled
  by the user or session. Enabling them retains sandbox, resource, same-origin,
  and browser request-policy enforcement.
- **Compatibility gate:** Curated core terminal behavior and golden-output
  parity before the Rust binary becomes the default. JavaScript behavior needs
  its own conformance suite in addition to legacy parity cases.

## Progress

- Created the parallel Cargo workspace with `lynx-core`, `lynx-browser`,
  `lynx-terminal`, `lynx-js`, and `lynx-rust` crates.
- Added file and HTTP(S) loading, HTML text/link/form/script extraction, a
  pancurses display, and an opt-in QuickJS bridge for inline and external
  scripts.
- Added `test/page-with-script.html`, a persistent inline-script fixture that
  verifies title and terminal-text mutation when run with
  `cargo run -p lynx-rust -- --javascript --dump test/page-with-script.html`.
- Added typed browser-session history and relative-link resolution. The curses
  UI now supports link selection, following, and back navigation; a file-backed
  regression test covers follow/back behavior.
- Added typed HTML form controls and successful-field serialization. The curses
  UI renders form values and submits the first form with `s`; GET submissions
  resolve relative actions and HTTP POST is supported by the request layer.
  Regression tests cover form parsing and GET query serialization.
- Added runtime configuration precedence for JavaScript: site config
  (`lynx.cfg` or `--config`), user config (`~/.lynxrc` or `--user-config`),
  `LYNX_RUST_JAVASCRIPT`, and mutually exclusive CLI enable/disable flags.
  Unit and command-path checks cover later-source overrides.
- Added document reload without growing browser history. The curses UI exposes
  it with `r`, and regression coverage confirms reloaded content replaces the
  current entry while back navigation remains intact.
- Added in-memory HTTP cookie persistence for the Rust browser session. A local
  HTTP regression test verifies that a `Set-Cookie` response is sent on the
  following request; persistent cookie storage remains future work.
- Added redirect-aware page loading. The browser now stores each HTTP response's
  final URL, so relative links, form actions, reloads, and history use the
  redirected destination. A local redirect test covers the resulting relative
  navigation.
- Added editable form values. The session only permits updates to text,
  textarea, and select controls; the curses UI exposes the first editable
  control with `e`, and form-submission coverage verifies the edited value is
  serialized into the request.
- Exposed forward history traversal through `BrowserSession` and the curses
  `f` key. The navigation regression now covers following a link, returning,
  and restoring the existing forward entry without a new fetch.
- Reworked HTML text extraction to traverse visible body content structurally.
  Terminal output now excludes document metadata, script, style, and template
  source while retaining script content for opt-in QuickJS execution.
- Added focused form interaction to the curses UI. Users can move through
  visible controls, edit text and textarea values, toggle checkboxes, cycle
  select options, and submit a selected submit button with its name/value.
  Browser-session tests cover the resulting successful-field serialization.
- Improved semantic terminal rendering. The structural extractor now preserves
  block and line boundaries, marks list items, emits image alternative labels,
  keeps inline text together, and remains resilient to malformed HTML.
- Added charset-aware document loading. Local and HTTP responses honor a
  byte-order mark, HTTP `Content-Type`, or HTML meta charset declaration before
  falling back to UTF-8; regression tests cover CP-1252/Latin-1 and BOM
  precedence.
- Added opt-in persistent HTTP cookie storage through `--cookie-file PATH`.
  The JSON store is loaded before navigation and saved after document loads;
  persistent cookies survive a new browser instance while session cookies do
  not.
- Enforced the JavaScript execution-time budget with QuickJS interrupt
  handling. Every setup or script evaluation has the configured deadline
  (250 ms by default), reports a distinct timeout error, and retains the
  existing memory and stack limits.
- Added opt-in `javascript:` link handling. Such links execute in the current
  QuickJS document context without a network request or history entry; string
  completions replace terminal content while other completions retain document
  mutations.
- Corrected document-script lifecycle behavior: scripts run for new loads,
  form submissions, and reloads, but never again when users edit controls or
  traverse pages retained in history.
- Enforced the JavaScript network-script default. HTTP(S) external scripts now
  remain blocked unless site/user/environment configuration or
  `--javascript-network` explicitly enables them; inline and local scripts
  remain available with JavaScript enabled.
- Restricted script discovery to supported classic JavaScript MIME types.
  Module and data scripts remain inert until their execution semantics are
  implemented, preventing non-code payloads from entering QuickJS.
- Enforced same-origin external-script loading. Even when network scripts are
  enabled, a cross-origin HTTP(S) script is rejected before it is fetched.
- Added deterministic deferred classic-script scheduling. Deferred external
  scripts run after immediate scripts in document order; async and module
  scripts remain inert until their asynchronous semantics are implemented.
- Established the initial Rust compatibility contract in
  `docs/rust-compatibility-contract.md`, including the Unix/Windows support
  matrix, subsystem inventory, JavaScript targets, and golden-output policy.
  Added golden rendering coverage for malformed HTML, script exclusion, and
  CP-1252 decoding.
- Added `.github/workflows/rust.yml` with locked Linux format/test/lint/dump
  checks and a Windows build/test gate. Recorded direct dependency and
  QuickJS licensing requirements in `docs/rust-dependency-notices.md`.
- Added a protocol dispatch boundary in `lynx-browser` for file and HTTP(S)
  loading, preserving shared decoding and final-URL behavior while leaving
  room for additional legacy schemes.
- Expanded the golden corpus with the legacy `special_urls.html` fixture to
  lock down visible text and unsupported-protocol link rendering.
- Added styled-text and relative-anchor link coverage from
  `test/test-styles.html` to the golden corpus.
- Added a public browser-model regression over `test/tags.html` covering link
  extraction, typed controls, textarea values, checkboxes, and select options.
- Formalized the QuickJS bridge behind the `JavaScriptEngine` trait so browser
  integration is decoupled from the concrete runtime implementation.
- Exposed the browser-style `window.document` global and covered title and
  body-text mutation through that access path.
- Added document event listeners with deterministic `DOMContentLoaded`
  dispatch after synchronous document scripts, including mutation coverage.
- Added deterministic `setTimeout`/`clearTimeout` scheduling with a
  post-document timer drain and ordering coverage.
- Added QuickJS pending-job draining for Promise microtasks between script,
  event, and timer phases, with a queue limit and regression coverage.
- Mirrored document event registration and dispatch onto the `window` global,
  with coverage for window-level `DOMContentLoaded` listeners.
- Added an origin-scoped `localStorage` API with standard key/value
  operations, preserved across runtime recreation during a browser session.
- Completed `localStorage` key enumeration and `length` behavior with
  regression coverage.
- Added separate in-context `sessionStorage` with the same key/value API,
  isolated from origin-persisted `localStorage`.
- Added an explicit error for unmediated `fetch` calls so scripts cannot gain
  ambient network access before browser request-policy integration is complete.
- Added mediated Promise-based `fetch(...).text()` loading through the browser
  request layer when JavaScript network access is explicitly enabled; requests
  remain limited to same-origin HTTP(S).
- Added policy regressions proving cross-origin and non-HTTP(S) fetches are
  rejected before transport access.
- Preserved fetch response metadata through the browser loader and exposed
  `status`, `ok`, `url`, and `text()` on mediated JavaScript responses.
- Added case-insensitive `response.headers.get()` access for string-valued
  response headers.
- Added mediated synchronous same-origin GET XHR with ready-state, status,
  response URL, and response-text support; unsupported/unmediated calls remain
  explicit errors.
- Added case-insensitive XHR `getResponseHeader()` access.
- Exposed read-only browser link data through `document.links`, including
  link text and resolved href values.
- Exposed read-only form data through `document.forms`, including actions,
  methods, control names, values, and control kinds.
- Applied JavaScript mutations to editable `document.forms` control values
  while retaining Rust-side control type and submission semantics.
- Applied JavaScript checkbox state changes and validated select values against
  their Rust-side option sets.
- Added basic asynchronous GET XHR behavior: `open(..., true)` defers the
  mediated response callback into the browser timer phase while synchronous
  GET XHR remains supported.
- Extended mediated requests with method, body, and request-header metadata;
  JavaScript `fetch` now supports POST-style request initialization and XHR
  supports POST plus `setRequestHeader`, subject to the browser policy.
- Preserved non-2xx HTTP statuses for mediated JavaScript requests so `fetch`
  resolves with `response.ok === false` and exposes the response body/status
  instead of treating HTTP errors as transport failures.
- Rechecked the final URL after mediated HTTP redirects and reject requests
  that leave the document origin, preserving same-origin enforcement across
  the complete redirect chain.
- Added a JavaScript conformance regression proving recursively scheduled
  Promise microtasks terminate at the configured 1,000-job event-loop limit.
- Added origin-isolation coverage proving `localStorage` persists across pages
  within one origin but is unavailable to a different origin.
- Made unsupported fetch policy options explicit: mediated fetch rejects
  non-`same-origin` modes and redirect policies other than `follow` instead
  of silently approximating them.
- Made credential behavior explicit as well: mediated fetch accepts only
  same-origin-compatible credential modes and rejects `omit`, which is not
  currently enforceable with the browser's shared cookie session.
- Added conformance coverage for rejected fetch `mode`, `credentials`, and
  `redirect` options.
- Added XHR coverage proving POST bodies and caller-supplied request headers
  reach the mediated browser request layer.
- Added deterministic XHR ready-state progression through states 2, 3, and 4,
  with regression coverage for `readystatechange` callback ordering.
- Added asynchronous XHR transport-error delivery through `onerror`, while
  preserving synchronous error propagation for blocking requests.
- Added asynchronous XHR cancellation with `abort()` and `onabort`; canceled
  requests are removed from the pending timer phase before transport starts.
- Added mediated `fetch(...).json()` response parsing alongside `text()`, with
  Promise-based JSON conformance coverage.
- Added XHR `responseType = 'json'` support and the parsed `response` value,
  with synchronous JSON-response coverage.
- Added XHR `load` event delivery after successful response completion,
  distinct from `readystatechange` and transport-error callbacks.
- Added terminal XHR `loadend` delivery after success, transport failure, or
  cancellation, with success-path ordering coverage.
- Added a deterministic XHR `progress` event for completed mediated responses,
  exposing loaded/total byte counts and `lengthComputable`.
- Added mediated `fetch` response cloning, preserving metadata and allowing
  independent `text()`/`json()` consumption by the original and clone.
- Expanded mediated response headers with case-insensitive `has()` and
  `forEach()` access, alongside existing `get()` behavior.
- Added response-header `keys()` enumeration for mediated fetch responses.
- Validated the workspace with formatting, unit tests, and Clippy. The
  remaining work is the browser-core parity and broader JavaScript host APIs
  described below.

## Planned work

1. Establish the compatibility contract
   - Inventory behavior by subsystem: CLI/configuration, URL/protocol handling,
     HTML/forms, terminal rendering, cookies/history/session,
     downloads/printing, charset conversion, and security-sensitive external
     execution.
   - Write the Unix/Windows support matrix, terminal and curses backend
     requirements, and a policy for unsupported legacy platforms.
   - Convert representative files in `test/` into golden terminal-output
     cases; add focused cases for links, forms, malformed HTML, encodings,
     configuration precedence, and URL resolution.
   - Define JavaScript-facing compatibility targets separately: required
     ECMAScript version, DOM/event APIs, timers/event-loop ordering, storage
     model, same-origin and fetch behavior, and explicitly unsupported
     web-platform APIs.

2. Bootstrap the Rust workspace and executable
   - Choose and integrate the Unix/Windows terminal backend behind a common
     curses-compatible interface; make Windows CI a required build gate.
   - Introduce reproducible Rust formatting, lint, unit, integration,
     golden-test, and cross-platform build commands in CI.
   - Preserve GPL-2.0-compatible licensing notices and record licenses/notices
     for `rquickjs`, QuickJS, and all new dependencies.

3. Rebuild the non-script terminal browser core
   - Implement typed equivalents of document, link, form, history, session,
     cookie, request, and configuration state.
   - Implement the curses event loop and keyboard navigation before feature
     expansion; retain the non-graphical, character-cell interaction model.
   - Implement URL parsing, local file and HTTP(S) retrieval, MIME/content
     decoding, redirect policy, and a protocol abstraction that can absorb
     additional legacy schemes in later phases.
   - Parse HTML into a DOM-independent terminal document model, then render it
     through the curses UI; implement forms, GET/POST submission, and document
     reload/history.
   - Implement configuration loading in the current precedence order:
     compile-time defaults, site config, user config, environment, then staged
     CLI options.

4. Add JavaScript as a sandboxed browser subsystem
   - Embed QuickJS through `rquickjs` behind a `JavaScriptRuntime` trait with
     per-document contexts, error reporting, bounded execution, interrupt/time
     limits, memory limits, and deterministic teardown.
   - Implement a Rust-owned DOM and event model independent of terminal
     rendering. Expose a standards-targeted `window`/`document`/element/form
     API to JavaScript and translate mutations into incremental terminal
     document refreshes.
   - Implement script discovery and execution order for inline, external,
     deferred, and async scripts; implement events, timers/microtasks,
     navigation-triggered cancellation, and `javascript:` URL results.
   - Implement browser-managed cookies, origin-scoped storage, and fetch/XHR
     requests through the existing Rust request layer; enforce same-origin,
     mixed-content, redirect, and user-agent permission policy before each
     request.
   - Add site/session configuration and CLI controls to enable JavaScript. Keep
     the default opt-in, deny filesystem/process access, and produce visible,
     traceable errors for blocked scripts and capabilities.

5. Reach parity incrementally and release safely
   - Add every fixed compatibility defect to the golden corpus; run C-versus-Rust
     output comparisons where deterministic.
   - Exercise interactive curses flows in a pseudo-terminal integration harness
     on Unix and Windows, including keyboard navigation, form editing/submission,
     reload/history, and script failures/timeouts.
   - Add JavaScript conformance tests for DOM mutation, event order,
     timers/microtasks, external-script loading, origin/storage isolation,
     navigation cancellation, fetch restrictions, resource exhaustion, and
     opt-in/opt-out behavior.
   - Document build/migration use, QuickJS dependency notices, JavaScript
     security defaults, supported platforms/protocols, and unsupported legacy
     behavior.
   - Keep the C implementation as the default until the agreed compatibility
     gates are met; provide an explicit opt-in path to the Rust binary during
     transition.

## Notes and considerations

- Broad browser-like JavaScript capability does not by itself provide graphical
  browser parity. CSS layout, canvas, media, workers, WebSockets, and other
  web-platform APIs need explicit inclusion in the JavaScript compatibility
  contract before implementation.
- QuickJS through `rquickjs` offers mature ECMAScript behavior but adds a C
  build dependency. Its toolchain, reproducibility, and Windows build behavior
  must be validated in the bootstrap phase.
- The legacy executable has security-sensitive features (external commands,
  CGI, local files, cookies, and network protocols). JavaScript must be
  isolated from those features by default, rather than inheriting their ambient
  privileges.
