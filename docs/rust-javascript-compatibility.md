# Rust JavaScript compatibility

The Rust browser exposes a deliberately bounded browser-owned JavaScript
surface. JavaScript is disabled by default and each page receives a fresh
QuickJS context. A context is discarded after page preparation or a
`javascript:` URL, so pending timers, event listeners, and request callbacks
cannot outlive the page that created them.

## Supported

- QuickJS ECMAScript execution with configured memory, stack, timeout, and
  pending-job limits.
- Classic inline and same-origin external scripts, including deferred scripts.
- `window`/`document` title and body text mutation.
- Document links and typed form controls, including text values, checkboxes,
  selects, and submit controls.
- DOM-style event listeners and dispatch, `DOMContentLoaded`, timers, and
  Promise jobs.
- Origin-scoped `localStorage`; session-scoped `sessionStorage` retained
  across same-origin page navigation within one browser process.
- Browser-mediated same-origin Fetch and XMLHttpRequest, including response
  headers, text/JSON bodies, redirects, request headers, POST bodies, and
  XHR lifecycle callbacks.
- `javascript:` URLs, including string completion replacement.

## Security and policy

- Network scripts require explicit opt-in.
- Fetch and XHR are restricted to HTTP(S), same-origin requests, and
  same-origin redirects.
- JavaScript cannot access host filesystem, process, terminal, or native
  network APIs directly.
- Unsupported request policies and blocked capabilities raise visible
  JavaScript errors.

## Explicitly unsupported

Modules and data scripts, asynchronous script execution, CSS layout, canvas,
media, workers, WebSockets, service workers, plugins, and graphical browser
APIs are not part of this contract. The terminal renderer remains
Rust-owned; JavaScript can mutate the supported document and form state but
cannot introduce graphical layout semantics.
