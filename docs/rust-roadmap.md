# Rust Lynx Roadmap

This roadmap is derived from `docs/rust-rewrite-plan.md`. The legacy C
implementation remains the default until the compatibility gates below are
met. The Rust implementation is currently an opt-in parallel implementation.

## Status

### Completed foundation

- Parallel Cargo workspace with `lynx-core`, `lynx-browser`, `lynx-terminal`,
  `lynx-js`, and `lynx-rust`.
- Local-file and HTTP(S) loading with redirects, final-URL handling, charset
  detection, cookies, and protocol dispatch.
- Structural terminal rendering for visible HTML, links, forms, lists,
  tables, images, malformed markup, and unsupported protocols.
- Interactive link, history, reload, form editing, form submission, and
  forward/back navigation flows.
- Opt-in QuickJS execution with bounded runtime and memory behavior,
  classic-script filtering, same-origin external scripts, deferred execution,
  `javascript:` URLs, DOM/document mutation, events, timers, microtasks,
  storage, mediated Fetch, and mediated XHR.
- Compatibility contract, golden rendering coverage, dependency notices,
  Linux CI checks, and a Windows build/test gate.

### Current milestone: browser-core parity — complete

Focus on deterministic behavior and compatibility coverage before adding
large new web-platform APIs.

- [x] Complete the subsystem compatibility inventory and identify remaining
  C-versus-Rust behavior gaps.
- [x] Expand golden-output comparisons for navigation, forms, encodings,
  configuration precedence, URL resolution, and terminal interaction.
- [x] Add deterministic terminal interaction coverage for keyboard navigation,
  editing, submission, reload/history, and script failures.
- [x] Define the supported Unix and modern Windows terminal matrix.
- [x] Keep unsupported legacy protocols and platforms explicit in user-facing
  documentation.

## Next milestone: JavaScript conformance — complete

- [x] Add conformance coverage for navigation-triggered script cancellation
  and lifecycle cleanup.
- [x] Complete event-loop ordering coverage across scripts, events, timers,
  Promise jobs, Fetch, and XHR.
- [x] Expand DOM and form APIs while preserving Rust-owned validation and
  submission semantics.
- [x] Verify origin isolation, cookie behavior, storage lifetime, redirect
  policy, and resource limits under multi-page sessions.
- [x] Document supported ECMAScript/browser APIs and explicitly unsupported
  APIs such as CSS layout, canvas, media, workers, and WebSockets.

## Following milestone: platform and release readiness — complete

- [x] Run reproducible locked format, test, lint, dump, and build checks on
  Linux and Windows.
- [x] Add release/build validation for the QuickJS C toolchain and all
  dependency license notices.
- [x] Add migration documentation and an explicit opt-in command path for the
  Rust executable.
- [x] Compare deterministic Rust output with the C implementation and record
  accepted differences.
- [x] Define the release acceptance matrix for terminal behavior, JavaScript
  behavior, supported protocols, and platform packaging.

## Proposed next steps and milestones

### Milestone 1: release candidate hardening

- [ ] Run the complete acceptance matrix on supported Linux and modern
  Windows environments, including interactive terminal sessions.
- [ ] Build a curated C-versus-Rust fixture corpus and review every
  deterministic output difference.
- [ ] Exercise package/install flows from a clean checkout with only locked
  dependencies and archive the complete dependency/license report.
- [ ] Resolve high-confidence compatibility defects without expanding into
  unsupported graphical or legacy-platform features.

### Milestone 2: opt-in field evaluation

- [ ] Publish the Rust executable as an explicitly opt-in preview while the C
  executable remains the default.
- [ ] Collect reproducible reports for terminal navigation, forms, history,
  cookies, redirects, encodings, and JavaScript policy behavior.
- [ ] Add each accepted defect and intentional difference to the compatibility
  contract, regression suite, or release acceptance matrix.
- [ ] Define a rollback path and preserve the C build as the supported fallback.

### Milestone 3: default-adoption decision

- [ ] Re-run all compatibility and security gates after field-evaluation
  fixes.
- [ ] Decide whether the Rust executable can become the default for supported
  Unix and Windows targets.
- [ ] If approved, retain an explicit switch to the C implementation during
  the transition and document migration and rollback procedures.
- [ ] If not approved, publish the blocking gaps and schedule the next focused
  parity milestone rather than broadening feature scope.

### Milestone 4: post-parity capability expansion

- [ ] Add downloads and printing only after the default-adoption decision and
  with explicit security and platform contracts.
- [ ] Extend the DOM/form surface based on real compatibility findings.
- [ ] Specify and separately review any future support for modules, async
  scripts, workers, WebSockets, CSS, canvas, or media.
- [ ] Reassess whether legacy protocols or platforms should remain C-only.

### Immediate next actions

1. Run the release acceptance matrix on clean Linux and Windows checkouts.
2. Compare the deterministic fixture corpus with the C executable.
3. Record blockers and accepted differences before changing the default path.

## Compatibility gates for default adoption

The Rust executable may replace the C executable as the default only when all
of the following are true:

1. Core terminal workflows pass the curated golden and pseudo-terminal suites.
2. JavaScript conformance tests pass for every API declared supported.
3. Linux and modern Windows builds, tests, and runtime checks pass.
4. Security defaults remain enforced: JavaScript is opt-in, host filesystem
   and process access are unavailable, and mediated requests obey origin and
   redirect policy.
5. Supported legacy behavior, known differences, migration steps, and
   dependency notices are documented.

## Out of scope until the compatibility gates pass

- Graphical-browser features such as CSS layout, canvas, media, and workers.
- Automatic telemetry or remote collection of browsing data.
- Making the Rust implementation the default executable.
- Dropping the C/autoconf build path or legacy platform support.
