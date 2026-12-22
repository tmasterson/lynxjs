// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

use lynx_core::{Document, FormControlKind, RuntimeConfig};
use rquickjs::{prelude::Func, Context, Error as QuickJsError, Runtime};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub trait JavaScriptEngine {
    fn execute(&self, source: &str) -> Result<(), JavaScriptError>;

    fn execute_document_scripts<'a, I>(
        &self,
        document: &mut Document,
        scripts: I,
    ) -> Result<(), JavaScriptError>
    where
        I: IntoIterator<Item = &'a str>;

    fn execute_javascript_url(
        &self,
        document: &mut Document,
        source: &str,
    ) -> Result<Option<String>, JavaScriptError>;
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JavaScriptFetchRequest {
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JavaScriptFetchResponse {
    pub url: String,
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub text: String,
}

pub type JavaScriptFetcher = Arc<
    dyn Fn(&JavaScriptFetchRequest) -> Result<JavaScriptFetchResponse, String>
        + Send
        + Sync
        + 'static,
>;

pub struct JavaScriptRuntime {
    context: Context,
    _runtime: Runtime,
    timeout: Duration,
    deadline: Arc<Mutex<Instant>>,
    timed_out: Arc<AtomicBool>,
    storage: Mutex<HashMap<String, String>>,
    session_storage: Mutex<HashMap<String, String>>,
    fetcher: Option<JavaScriptFetcher>,
}

impl JavaScriptRuntime {
    pub fn new(config: &RuntimeConfig) -> Result<Self, JavaScriptError> {
        Self::new_with_storage_and_fetcher(config, HashMap::new(), None)
    }

    pub fn new_with_storage(
        config: &RuntimeConfig,
        storage: HashMap<String, String>,
    ) -> Result<Self, JavaScriptError> {
        Self::new_with_storage_and_session_storage_and_fetcher(
            config,
            storage,
            HashMap::new(),
            None,
        )
    }

    pub fn new_with_storage_and_fetcher(
        config: &RuntimeConfig,
        storage: HashMap<String, String>,
        fetcher: Option<JavaScriptFetcher>,
    ) -> Result<Self, JavaScriptError> {
        Self::new_with_storage_and_session_storage_and_fetcher(
            config,
            storage,
            HashMap::new(),
            fetcher,
        )
    }

    pub fn new_with_storage_and_session_storage_and_fetcher(
        config: &RuntimeConfig,
        storage: HashMap<String, String>,
        session_storage: HashMap<String, String>,
        fetcher: Option<JavaScriptFetcher>,
    ) -> Result<Self, JavaScriptError> {
        let runtime = Runtime::new().map_err(JavaScriptError::engine)?;
        runtime.set_memory_limit(config.javascript_memory_limit_bytes);
        runtime.set_max_stack_size(config.javascript_memory_limit_bytes / 4);
        let timeout = Duration::from_millis(config.javascript_timeout_ms);
        let deadline = Arc::new(Mutex::new(Instant::now() + timeout));
        let timed_out = Arc::new(AtomicBool::new(false));
        let interrupt_deadline = Arc::clone(&deadline);
        let interrupt_timed_out = Arc::clone(&timed_out);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            if Instant::now()
                >= *interrupt_deadline
                    .lock()
                    .expect("deadline lock is available")
            {
                interrupt_timed_out.store(true, Ordering::Relaxed);
                true
            } else {
                false
            }
        })));
        let context = Context::full(&runtime).map_err(JavaScriptError::engine)?;

        Ok(Self {
            context,
            _runtime: runtime,
            timeout,
            deadline,
            timed_out,
            storage: Mutex::new(storage),
            session_storage: Mutex::new(session_storage),
            fetcher,
        })
    }

    pub fn storage_snapshot(&self) -> HashMap<String, String> {
        self.storage
            .lock()
            .expect("storage lock is available")
            .clone()
    }

    pub fn session_storage_snapshot(&self) -> HashMap<String, String> {
        self.session_storage
            .lock()
            .expect("session storage lock is available")
            .clone()
    }

    pub fn execute(&self, source: &str) -> Result<(), JavaScriptError> {
        *self.deadline.lock().expect("deadline lock is available") = Instant::now() + self.timeout;
        self.timed_out.store(false, Ordering::Relaxed);
        self.context
            .with(|context| context.eval::<(), _>(source))
            .map_err(|error| {
                if self.timed_out.load(Ordering::Relaxed) {
                    JavaScriptError::Timeout(self.timeout.as_millis() as u64)
                } else {
                    JavaScriptError::engine(error)
                }
            })
    }

    pub fn execute_document_scripts<'a>(
        &self,
        document: &mut Document,
        scripts: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), JavaScriptError> {
        self.install_document(document)?;

        for script in scripts {
            self.execute(script)?;
            self.drain_pending_jobs()?;
        }

        self.execute("document.dispatchEvent({ type: 'DOMContentLoaded' });")?;
        self.drain_pending_jobs()?;
        self.execute("globalThis.__runTimers();")?;
        self.drain_pending_jobs()?;
        self.update_document(document)
    }

    pub fn execute_javascript_url(
        &self,
        document: &mut Document,
        source: &str,
    ) -> Result<Option<String>, JavaScriptError> {
        self.install_document(document)?;
        let source = serde_json::to_string(source).map_err(JavaScriptError::engine)?;
        let expression = format!(
            "JSON.stringify((() => {{ const completion = eval({source}); \
             return typeof completion === 'string' ? completion : null; }})())"
        );
        let completion = self
            .context
            .with(|context| context.eval::<String, _>(expression))
            .map_err(JavaScriptError::engine)?;
        let completion =
            serde_json::from_str::<Option<String>>(&completion).map_err(JavaScriptError::engine)?;
        self.drain_pending_jobs()?;
        self.update_document(document)?;

        Ok(completion)
    }

    fn drain_pending_jobs(&self) -> Result<(), JavaScriptError> {
        const MAX_PENDING_JOBS: usize = 1_000;
        self.context.with(|context| {
            for _ in 0..MAX_PENDING_JOBS {
                if !context.execute_pending_job() {
                    return Ok(());
                }
            }
            Err(JavaScriptError::EventLoopLimit(MAX_PENDING_JOBS))
        })
    }

    fn install_document(&self, document: &Document) -> Result<(), JavaScriptError> {
        let state = DocumentState {
            title: document.title.clone(),
            text: document.text.clone(),
            links: document
                .links
                .iter()
                .map(|link| LinkState {
                    text: link.text.clone(),
                    href: link.href.clone(),
                })
                .collect(),
            forms: document
                .forms
                .iter()
                .map(|form| FormState {
                    action: form.action.clone(),
                    method: form.method.clone(),
                    controls: form
                        .controls
                        .iter()
                        .map(|control| ControlState {
                            name: control.name.clone(),
                            value: control.value.clone(),
                            kind: match &control.kind {
                                FormControlKind::Text => "text",
                                FormControlKind::Hidden => "hidden",
                                FormControlKind::TextArea => "textarea",
                                FormControlKind::Select { .. } => "select",
                                FormControlKind::Checkbox { .. } => "checkbox",
                                FormControlKind::Submit => "submit",
                            }
                            .to_owned(),
                            checked: match &control.kind {
                                FormControlKind::Checkbox { checked } => Some(*checked),
                                _ => None,
                            },
                            options: match &control.kind {
                                FormControlKind::Select { options } => options.clone(),
                                _ => Vec::new(),
                            },
                        })
                        .collect(),
                })
                .collect(),
        };
        let state = RuntimeState {
            document: state,
            storage: self
                .storage
                .lock()
                .expect("storage lock is available")
                .clone(),
            session_storage: self
                .session_storage
                .lock()
                .expect("session storage lock is available")
                .clone(),
        };
        let state = serde_json::to_string(&state).map_err(JavaScriptError::engine)?;
        let setup = format!(
            "globalThis.window = globalThis; \
             const bodyText = {{ value: {state}.document.text }}; \
             const body = {{}}; \
             Object.defineProperties(body, {{ \
               innerText: {{ get: function() {{ return bodyText.value; }}, \
                 set: function(value) {{ bodyText.value = String(value); }} }}, \
               textContent: {{ get: function() {{ return bodyText.value; }}, \
                 set: function(value) {{ bodyText.value = String(value); }} }} \
             }}); \
             const eventListeners = {{}}; \
             const storageData = {state}.storage; \
             const sessionStorageData = {state}.session_storage; \
             const createStorage = function(data) {{ \
               const storage = {{ \
                 getItem: function(key) {{ \
                   key = String(key); \
                   return Object.prototype.hasOwnProperty.call(data, key) \
                     ? data[key] : null; \
                 }}, \
                 setItem: function(key, value) {{ \
                   data[String(key)] = String(value); \
                 }}, \
                 removeItem: function(key) {{ \
                   delete data[String(key)]; \
                 }}, \
                 clear: function() {{ \
                   Object.keys(data).forEach(function(key) {{ delete data[key]; }}); \
                 }}, \
                 key: function(index) {{ \
                   return Object.keys(data)[Number(index)] ?? null; \
                 }} \
               }}; \
               Object.defineProperty(storage, 'length', {{ \
                 get: function() {{ return Object.keys(data).length; }} \
               }}); \
               return storage; \
             }}; \
             const localStorage = createStorage(storageData); \
             const sessionStorage = createStorage(sessionStorageData); \
             const timers = []; \
             let nextTimerId = 1; \
             globalThis.document = {{ \
               title: {state}.document.title, \
               body: body, \
               links: {state}.document.links, \
               forms: {state}.document.forms, \
               addEventListener: function(type, listener) {{ \
               if (typeof listener !== 'function') return; \
               (eventListeners[type] || (eventListeners[type] = [])).push(listener); \
               }}, \
               dispatchEvent: function(event) {{ \
               const listeners = eventListeners[event.type] || []; \
               listeners.slice().forEach(function(listener) {{ listener.call(this, event); }}, this); \
               return true; \
               }} \
             }}; \
             globalThis.setTimeout = function(callback, _delay) {{ \
               const id = nextTimerId++; \
               if (typeof callback === 'function') timers.push({{ id: id, callback: callback }}); \
               return id; \
             }}; \
             globalThis.clearTimeout = function(id) {{ \
               for (const timer of timers) if (timer.id === id) timer.callback = null; \
             }}; \
             globalThis.__runTimers = function() {{ \
               const pending = timers.splice(0); \
               pending.forEach(function(timer) {{ \
               if (timer.callback) timer.callback(); \
               }}); \
             }}; \
             globalThis.localStorage = localStorage; \
             globalThis.sessionStorage = sessionStorage; \
             globalThis.window.document = globalThis.document; \
             globalThis.window.addEventListener = \
               globalThis.document.addEventListener.bind(globalThis.document); \
             globalThis.window.dispatchEvent = \
               globalThis.document.dispatchEvent.bind(globalThis.document);"
        );
        self.execute(&setup)?;
        if let Some(fetcher) = &self.fetcher {
            let fetcher = Arc::clone(fetcher);
            self.context
                .with(|context| {
                    context.globals().set(
                        "__hostFetch",
                        Func::from(move |request: String| -> Result<String, QuickJsError> {
                            let request = serde_json::from_str::<JavaScriptFetchRequest>(&request)
                                .map_err(JavaScriptError::engine)
                                .map_err(|error| {
                                    QuickJsError::new_from_js_message(
                                        "fetch request",
                                        "JSON",
                                        error.to_string(),
                                    )
                                })?;
                            let response = fetcher(&request).map_err(|error| {
                                QuickJsError::new_from_js_message("fetch", "String", error)
                            })?;
                            serde_json::to_string(&response)
                                .map_err(JavaScriptError::engine)
                                .map_err(|error| {
                                    QuickJsError::new_from_js_message(
                                        "fetch response",
                                        "JSON",
                                        error.to_string(),
                                    )
                                })
                        }),
                    )
                })
                .map_err(JavaScriptError::engine)?;
        } else {
            self.execute(
                "globalThis.__hostFetch = function() { \
                   throw new Error('fetch is unavailable until browser mediation is enabled'); \
                 };",
            )?;
            self.execute("globalThis.__hostFetchEnabled = false;")?;
        }
        self.execute(
            "globalThis.__hostFetchEnabled = globalThis.__hostFetchEnabled ?? true; \
             const performRequest = function(url, method, body, headers) { \
               return JSON.parse(__hostFetch(JSON.stringify({ \
                 url: String(url), method: String(method).toUpperCase(), \
                 body: body == null ? null : String(body), headers: headers || {} \
               }))); \
             }; \
             globalThis.fetch = function(url, init) { \
               init = init || {}; \
               if (init.mode && init.mode !== 'same-origin') \
                 throw new Error('only same-origin fetch mode is supported'); \
               if (init.redirect && init.redirect !== 'follow') \
                 throw new Error('only follow fetch redirects are supported'); \
               if (init.credentials && init.credentials !== 'same-origin' && \
                   init.credentials !== 'include') \
                 throw new Error('only same-origin fetch credentials are supported'); \
               const response = performRequest(url, init.method || 'GET', \
                 init.body, init.headers); \
               const createResponse = function(response) { \
                 const result = { \
                 url: response.url, status: response.status, \
                 ok: response.status >= 200 && response.status < 300, \
                 headers: { \
                   get: function(name) { \
                     return response.headers[String(name).toLowerCase()] ?? null; \
                   }, \
                   has: function(name) { \
                     return Object.prototype.hasOwnProperty.call( \
                       response.headers, String(name).toLowerCase()); \
                   }, \
                   forEach: function(callback) { \
                     Object.keys(response.headers).forEach(function(name) { \
                       callback(response.headers[name], name); \
                     }); \
                   }, \
                   keys: function() { return Object.keys(response.headers); } \
                 }, \
                 text: function() { return Promise.resolve(response.text); }, \
                 json: function() { return Promise.resolve(JSON.parse(response.text)); } \
                 }; \
                 result.clone = function() { return createResponse(response); }; \
                 return result; \
               }; \
               return Promise.resolve(createResponse(response)); \
             }; \
             globalThis.XMLHttpRequest = function() { \
               this.readyState = 0; this.status = 0; this.responseText = ''; \
               this.response = null; this.responseType = ''; \
               this.responseURL = ''; this.responseHeaders = {}; \
               this.onreadystatechange = null; \
               this.onerror = null; \
               this.onload = null; \
               this.onloadend = null; \
               this.onprogress = null; \
               this.onabort = null; \
               this.requestHeaders = {}; \
               this.timerId = 0; \
               this.async = true; \
               this.open = function(method, url, async) { \
                 method = String(method).toUpperCase(); \
                 if (method !== 'GET' && method !== 'POST') \
                   throw new Error('only GET and POST XMLHttpRequest are supported'); \
                 this.requestMethod = method; \
                 this.requestURL = String(url); \
                 this.async = async !== false; this.readyState = 1; \
               }; \
               this.setRequestHeader = function(name, value) { \
                 this.requestHeaders[String(name).toLowerCase()] = String(value); \
               }; \
               this.send = function(body) { \
                 if (this.readyState !== 1) \
                   throw new Error('XMLHttpRequest.open must be called first'); \
                 const complete = function(xhr) { \
                   xhr.readyState = 2; \
                   if (typeof xhr.onreadystatechange === 'function') \
                     xhr.onreadystatechange.call(xhr); \
                   xhr.readyState = 3; \
                   if (typeof xhr.onreadystatechange === 'function') \
                     xhr.onreadystatechange.call(xhr); \
                   const response = performRequest(xhr.requestURL, xhr.requestMethod, body, \
                     xhr.requestHeaders); \
                   xhr.status = response.status; xhr.responseText = response.text; \
                   xhr.response = xhr.responseType === 'json' \
                     ? JSON.parse(response.text) : response.text; \
                   xhr.responseURL = response.url; xhr.responseHeaders = response.headers; \
                   if (typeof xhr.onprogress === 'function') \
                     xhr.onprogress.call(xhr, { loaded: response.text.length, \
                       total: response.text.length, lengthComputable: true }); \
                   xhr.readyState = 4; \
                   if (typeof xhr.onreadystatechange === 'function') \
                     xhr.onreadystatechange.call(xhr); \
                   if (typeof xhr.onload === 'function') xhr.onload.call(xhr); \
                   if (typeof xhr.onloadend === 'function') xhr.onloadend.call(xhr); \
                 }; \
                 if (this.async && globalThis.__hostFetchEnabled) { \
                   const xhr = this; \
                   this.timerId = nextTimerId++; \
                   timers.push({ id: this.timerId, callback: function() { \
                     try { complete(xhr); } catch (error) { \
                       xhr.readyState = 4; \
                       if (typeof xhr.onreadystatechange === 'function') \
                         xhr.onreadystatechange.call(xhr); \
                       const hasErrorHandler = typeof xhr.onerror === 'function'; \
                       if (hasErrorHandler) xhr.onerror.call(xhr, error); \
                       if (typeof xhr.onloadend === 'function') xhr.onloadend.call(xhr); \
                       if (!hasErrorHandler) throw error; \
                     } \
                   } }); \
                 } else { \
                   complete(this); \
                 } \
               }; \
               this.abort = function() { \
                 if (this.timerId) { \
                     clearTimeout(this.timerId); this.timerId = 0; \
                     this.readyState = 0; this.status = 0; \
                     this.responseText = ''; this.responseURL = ''; \
                     if (typeof this.onabort === 'function') this.onabort.call(this); \
                     if (typeof this.onloadend === 'function') this.onloadend.call(this); \
                 } \
               }; \
               this.getResponseHeader = function(name) { \
                 return this.responseHeaders[String(name).toLowerCase()] ?? null; \
               }; \
             };",
        )
    }

    fn update_document(&self, document: &mut Document) -> Result<(), JavaScriptError> {
        let state = self
            .context
            .with(|context| {
                context.eval::<String, _>(
                    "JSON.stringify({\
                     document: {\
                       title: String(globalThis.document.title ?? ''),\
                       text: String(globalThis.document.body?.innerText \
                           ?? globalThis.document.body?.textContent ?? ''),\
                       forms: globalThis.document.forms ?? []\
                     },\
                     storage: storageData,\
                     session_storage: sessionStorageData\
                     })",
                )
            })
            .map_err(JavaScriptError::engine)?;
        let state =
            serde_json::from_str::<RuntimeState>(&state).map_err(JavaScriptError::engine)?;
        document.title = state.document.title;
        document.text = state.document.text;
        for (form, updated_form) in document.forms.iter_mut().zip(state.document.forms) {
            for (control, updated_control) in form.controls.iter_mut().zip(updated_form.controls) {
                if control.is_editable() {
                    control.value = updated_control.value.clone();
                }
                match &mut control.kind {
                    FormControlKind::Checkbox { checked } => {
                        if let Some(updated) = updated_control.checked {
                            *checked = updated;
                        }
                    }
                    FormControlKind::Select { options } => {
                        if options.contains(&updated_control.value) {
                            control.value = updated_control.value;
                        }
                    }
                    _ => {}
                }
            }
        }
        *self.storage.lock().expect("storage lock is available") = state.storage;
        *self
            .session_storage
            .lock()
            .expect("session storage lock is available") = state.session_storage;

        Ok(())
    }
}

impl JavaScriptEngine for JavaScriptRuntime {
    fn execute(&self, source: &str) -> Result<(), JavaScriptError> {
        JavaScriptRuntime::execute(self, source)
    }

    fn execute_document_scripts<'a, I>(
        &self,
        document: &mut Document,
        scripts: I,
    ) -> Result<(), JavaScriptError>
    where
        I: IntoIterator<Item = &'a str>,
    {
        JavaScriptRuntime::execute_document_scripts(self, document, scripts)
    }

    fn execute_javascript_url(
        &self,
        document: &mut Document,
        source: &str,
    ) -> Result<Option<String>, JavaScriptError> {
        JavaScriptRuntime::execute_javascript_url(self, document, source)
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct DocumentState {
    title: String,
    text: String,
    #[serde(default)]
    links: Vec<LinkState>,
    #[serde(default)]
    forms: Vec<FormState>,
}

#[derive(Debug, Deserialize, Serialize)]
struct LinkState {
    text: String,
    href: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct FormState {
    action: String,
    method: String,
    controls: Vec<ControlState>,
}

#[derive(Debug, Deserialize, Serialize)]
struct ControlState {
    name: String,
    value: String,
    kind: String,
    #[serde(default)]
    checked: Option<bool>,
    #[serde(default)]
    options: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct RuntimeState {
    document: DocumentState,
    storage: HashMap<String, String>,
    #[serde(default)]
    session_storage: HashMap<String, String>,
}

#[derive(Debug, Error)]
pub enum JavaScriptError {
    #[error("JavaScript execution exceeded the {0}ms time limit")]
    Timeout(u64),
    #[error("JavaScript pending-job queue exceeded the {0} job limit")]
    EventLoopLimit(usize),
    #[error("JavaScript engine error: {0}")]
    Engine(String),
}

impl JavaScriptError {
    fn engine(error: impl std::fmt::Display) -> Self {
        Self::Engine(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use lynx_core::{FormControlKind, RuntimeConfig};

    use super::{JavaScriptFetchRequest, JavaScriptFetcher, JavaScriptRuntime};

    #[test]
    fn executes_ecmascript() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();

        runtime.execute("const answer = 6 * 7;").unwrap();
    }

    #[test]
    fn scripts_can_update_the_terminal_document() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["document.title = 'After'; document.body.innerText = 'New text';"],
            )
            .unwrap();

        assert_eq!(document.title, "After");
        assert_eq!(document.text, "New text");
    }

    #[test]
    fn exposes_document_links_to_javascript() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Links".to_owned(),
            text: "Body".to_owned(),
            links: vec![lynx_core::Link {
                text: "Next".to_owned(),
                href: "/next.html".to_owned(),
            }],
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["document.body.innerText = document.links[0].text + ':' + \
                  document.links[0].href;"],
            )
            .unwrap();

        assert_eq!(document.text, "Next:/next.html");
    }

    #[test]
    fn exposes_document_forms_to_javascript() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Forms".to_owned(),
            text: "Body".to_owned(),
            links: Vec::new(),
            forms: vec![lynx_core::Form {
                action: "/submit".to_owned(),
                method: "POST".to_owned(),
                controls: vec![lynx_core::FormControl {
                    name: "query".to_owned(),
                    value: "lynx".to_owned(),
                    kind: FormControlKind::Text,
                }],
            }],
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                [
                    "document.body.innerText = document.forms[0].method + ':' + \
                  document.forms[0].controls[0].name + ':' + \
                  document.forms[0].controls[0].kind;",
                ],
            )
            .unwrap();

        assert_eq!(document.text, "POST:query:text");
    }

    #[test]
    fn applies_javascript_form_value_mutations() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Forms".to_owned(),
            text: "Body".to_owned(),
            links: Vec::new(),
            forms: vec![lynx_core::Form {
                action: "/submit".to_owned(),
                method: "POST".to_owned(),
                controls: vec![lynx_core::FormControl {
                    name: "query".to_owned(),
                    value: "before".to_owned(),
                    kind: FormControlKind::Text,
                }],
            }],
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["document.forms[0].controls[0].value = 'after';"],
            )
            .unwrap();

        assert_eq!(document.forms[0].controls[0].value, "after");
    }

    #[test]
    fn applies_javascript_checkbox_mutations() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Forms".to_owned(),
            text: "Body".to_owned(),
            links: Vec::new(),
            forms: vec![lynx_core::Form {
                action: "/submit".to_owned(),
                method: "GET".to_owned(),
                controls: vec![lynx_core::FormControl {
                    name: "remember".to_owned(),
                    value: "yes".to_owned(),
                    kind: FormControlKind::Checkbox { checked: false },
                }],
            }],
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["document.forms[0].controls[0].checked = true;"],
            )
            .unwrap();

        assert!(matches!(
            document.forms[0].controls[0].kind,
            FormControlKind::Checkbox { checked: true }
        ));
    }

    #[test]
    fn exposes_document_through_the_window_global() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["window.document.title = 'After'; window.document.body.textContent = 'New text';"],
            )
            .unwrap();

        assert_eq!(document.title, "After");
        assert_eq!(document.text, "New text");
    }

    #[test]
    fn dispatches_dom_content_loaded_after_document_scripts() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                [
                    "document.addEventListener('DOMContentLoaded', function() { \
                    document.body.innerText += ' loaded'; \
                });",
                ],
            )
            .unwrap();

        assert_eq!(document.text, "Old text loaded");
    }

    #[test]
    fn drains_timers_after_dom_content_loaded() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                [
                    "document.addEventListener('DOMContentLoaded', function() { \
                    document.body.innerText += ' dom'; \
                }); \
                setTimeout(function() { document.body.innerText += ' timer'; }, 0);",
                ],
            )
            .unwrap();

        assert_eq!(document.text, "Old text dom timer");
    }

    #[test]
    fn drains_promise_jobs_before_updating_the_document() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["Promise.resolve().then(function() { \
                    document.body.innerText += ' microtask'; \
                });"],
            )
            .unwrap();

        assert_eq!(document.text, "Old text microtask");
    }

    #[test]
    fn window_event_listeners_receive_document_events() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["window.addEventListener('DOMContentLoaded', function() { \
                    document.body.innerText += ' window'; \
                });"],
            )
            .unwrap();

        assert_eq!(document.text, "Old text window");
    }

    #[test]
    fn exposes_local_storage_key_value_operations() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["localStorage.setItem('answer', 42); \
                  document.body.innerText = localStorage.getItem('answer'); \
                  localStorage.removeItem('answer');"],
            )
            .unwrap();

        assert_eq!(document.text, "42");
    }

    #[test]
    fn local_storage_exposes_length_and_keys() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["localStorage.setItem('first', 'one'); \
                  localStorage.setItem('second', 'two'); \
                  document.body.innerText = localStorage.length + ':' + \
                    localStorage.key(0) + ':' + localStorage.key(1);"],
            )
            .unwrap();

        assert_eq!(document.text, "2:first:second");
    }

    #[test]
    fn exposes_separate_session_storage() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        runtime
            .execute_document_scripts(
                &mut document,
                ["sessionStorage.setItem('mode', 'temporary'); \
                  document.body.innerText = sessionStorage.getItem('mode') + ':' + \
                    localStorage.getItem('mode');"],
            )
            .unwrap();

        assert_eq!(document.text, "temporary:null");
    }

    #[test]
    fn denies_unmediated_fetch_with_an_explicit_error() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["try { fetch('/resource'); } catch (error) { \
                    document.body.innerText = error.message; \
                }"],
            )
            .unwrap();

        assert_eq!(
            document.text,
            "fetch is unavailable until browser mediation is enabled"
        );
    }

    #[test]
    fn rejects_unsupported_fetch_policy_options_explicitly() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["try { fetch('/resource', { mode: 'cors' }); } \
                  catch (error) { document.body.innerText = error.message; }"],
            )
            .unwrap();

        assert_eq!(document.text, "only same-origin fetch mode is supported");

        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();
        runtime
            .execute_document_scripts(
                &mut document,
                ["try { fetch('/resource', { credentials: 'omit' }); } \
                  catch (error) { document.body.innerText = error.message; }"],
            )
            .unwrap();

        assert_eq!(
            document.text,
            "only same-origin fetch credentials are supported"
        );

        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();
        runtime
            .execute_document_scripts(
                &mut document,
                ["try { fetch('/resource', { redirect: 'manual' }); } \
                  catch (error) { document.body.innerText = error.message; }"],
            )
            .unwrap();

        assert_eq!(document.text, "only follow fetch redirects are supported");
    }

    #[test]
    fn denies_unmediated_xhr_with_an_explicit_error() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["try { const xhr = new XMLHttpRequest(); xhr.open('GET', '/resource'); xhr.send(); } \
                  catch (error) { \
                    document.body.innerText = error.message; \
                }"],
            )
            .unwrap();

        assert_eq!(
            document.text,
            "fetch is unavailable until browser mediation is enabled"
        );
    }

    #[test]
    fn mediated_xhr_returns_response_text_and_status() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            let mut headers = HashMap::new();
            headers.insert("content-type".to_owned(), "text/plain".to_owned());
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers,
                text: format!("xhr:{}", request.url),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource'); \
                  xhr.onreadystatechange = function() { \
                    if (xhr.readyState === 4) \
                      document.body.innerText = xhr.status + ':' + \
                        xhr.getResponseHeader('Content-Type') + ':' + xhr.responseText; \
                  }; \
                  xhr.send();"],
            )
            .unwrap();

        assert_eq!(document.text, "200:text/plain:xhr:/resource");
    }

    #[test]
    fn mediated_async_xhr_completes_during_timer_drain() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: format!("async:{}", request.url),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', true); \
                  xhr.onreadystatechange = function() { \
                    if (xhr.readyState === 4) \
                      document.body.innerText = xhr.status + ':' + xhr.responseText; \
                  }; \
                  xhr.send(); \
                  document.body.innerText = 'pending';"],
            )
            .unwrap();

        assert_eq!(document.text, "200:async:/resource");
    }

    #[test]
    fn mediated_xhr_passes_post_body_and_request_headers() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            assert_eq!(request.method, "POST");
            assert_eq!(request.body.as_deref(), Some("name=lynx"));
            assert_eq!(
                request.headers.get("x-test").map(String::as_str),
                Some("yes")
            );
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 201,
                headers: HashMap::new(),
                text: "created".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('POST', '/submit', false); \
                  xhr.setRequestHeader('X-Test', 'yes'); \
                  xhr.send('name=lynx'); \
                  document.body.innerText = xhr.status + ':' + xhr.responseText;"],
            )
            .unwrap();

        assert_eq!(document.text, "201:created");
    }

    #[test]
    fn mediated_xhr_reports_ready_state_progression() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: "done".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const states = []; const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', false); \
                  xhr.onreadystatechange = function() { states.push(xhr.readyState); }; \
                  xhr.send(); document.body.innerText = states.join(',');"],
            )
            .unwrap();

        assert_eq!(document.text, "2,3,4");
    }

    #[test]
    fn mediated_xhr_parses_json_response_type() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: r#"{"answer":42}"#.to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/data', false); xhr.responseType = 'json'; \
                  xhr.send(); document.body.innerText = xhr.response.answer;"],
            )
            .unwrap();

        assert_eq!(document.text, "42");
    }

    #[test]
    fn mediated_xhr_dispatches_load_after_completion() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: "done".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', false); \
                  xhr.onload = function() { document.body.innerText = xhr.responseText; }; \
                  xhr.onloadend = function() { document.body.innerText += ':end'; }; \
                  xhr.send();"],
            )
            .unwrap();

        assert_eq!(document.text, "done:end");
    }

    #[test]
    fn mediated_xhr_reports_complete_progress() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: "done".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', false); \
                  xhr.onprogress = function(event) { \
                    document.body.innerText = event.loaded + ':' + event.total + ':' + \
                      event.lengthComputable; \
                  }; xhr.send();"],
            )
            .unwrap();

        assert_eq!(document.text, "4:4:true");
    }

    #[test]
    fn mediated_async_xhr_reports_transport_errors() {
        let fetcher: JavaScriptFetcher =
            Arc::new(|_request: &JavaScriptFetchRequest| Err("connection failed".to_owned()));
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', true); \
                  xhr.onerror = function(error) { document.body.innerText = error.message; }; \
                  xhr.send();"],
            )
            .unwrap();

        assert_eq!(
            document.text,
            "Error converting from js 'fetch' into type 'String': connection failed"
        );
    }

    #[test]
    fn mediated_async_xhr_can_be_aborted_before_completion() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: "unexpected".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["const xhr = new XMLHttpRequest(); \
                  xhr.open('GET', '/resource', true); \
                  xhr.onabort = function() { document.body.innerText = 'aborted'; }; \
                  xhr.send(); xhr.abort();"],
            )
            .unwrap();

        assert_eq!(document.text, "aborted");
    }

    #[test]
    fn mediated_fetch_returns_response_text() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            let mut headers = HashMap::new();
            headers.insert("content-type".to_owned(), "text/plain".to_owned());
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers,
                text: format!("fetched:{}", request.url),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["fetch('/resource').then(function(response) { \
                   let names = ''; \
                   response.headers.forEach(function(_value, name) { names += name; }); \
                   document.title = response.status + ':' + response.ok + ':' + response.url \
                     + ':' + response.headers.get('Content-Type') + ':' + \
                     response.headers.has('CONTENT-TYPE') + ':' + names + ':' + \
                     response.headers.keys().join(','); \
                       return response.text(); \
                     }).then(function(text) { document.body.innerText = text; });"],
            )
            .unwrap();

        assert_eq!(document.text, "fetched:/resource");
        assert_eq!(
            document.title,
            "200:true:/resource:text/plain:true:content-type:content-type"
        );
    }

    #[test]
    fn mediated_fetch_parses_json_responses() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: r#"{"answer":42}"#.to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                [
                    "fetch('/data').then(function(response) { return response.json(); }) \
                  .then(function(data) { document.body.innerText = data.answer; });",
                ],
            )
            .unwrap();

        assert_eq!(document.text, "42");
    }

    #[test]
    fn mediated_fetch_clones_response_metadata_and_body() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 200,
                headers: HashMap::new(),
                text: "copied".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                ["fetch('/data').then(function(response) { \
                    const copy = response.clone(); \
                    return Promise.all([response.text(), copy.text()]); \
                  }).then(function(values) { \
                    document.body.innerText = values.join(':'); \
                  });"],
            )
            .unwrap();

        assert_eq!(document.text, "copied:copied");
    }

    #[test]
    fn mediated_fetch_passes_method_headers_and_body() {
        let fetcher: JavaScriptFetcher = Arc::new(|request: &JavaScriptFetchRequest| {
            assert_eq!(request.method, "POST");
            assert_eq!(request.body.as_deref(), Some("a=1"));
            assert_eq!(
                request.headers.get("X-Test").map(String::as_str),
                Some("yes")
            );
            Ok(super::JavaScriptFetchResponse {
                url: request.url.to_owned(),
                status: 201,
                headers: HashMap::new(),
                text: "created".to_owned(),
            })
        });
        let runtime = JavaScriptRuntime::new_with_storage_and_fetcher(
            &RuntimeConfig::default(),
            Default::default(),
            Some(fetcher),
        )
        .unwrap();
        let mut document = lynx_core::Document::empty();

        runtime
            .execute_document_scripts(
                &mut document,
                [
                    "fetch('/submit', { method: 'POST', headers: { 'X-Test': 'yes' }, \
                    body: 'a=1' }).then(function(response) { \
                      document.body.innerText = response.status + ':'; \
                      return response.text(); \
                    }).then(function(text) { document.body.innerText += text; });",
                ],
            )
            .unwrap();

        assert_eq!(document.text, "201:created");
    }

    #[test]
    fn interrupts_scripts_that_exceed_the_time_limit() {
        let config = RuntimeConfig {
            javascript_timeout_ms: 1,
            ..RuntimeConfig::default()
        };
        let runtime = JavaScriptRuntime::new(&config).unwrap();

        assert!(matches!(
            runtime.execute("while (true) {}"),
            Err(super::JavaScriptError::Timeout(1))
        ));
    }

    #[test]
    fn limits_unbounded_promise_microtasks() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document::empty();

        let error = runtime
            .execute_document_scripts(
                &mut document,
                ["(function schedule() { \
                    Promise.resolve().then(schedule); \
                  })();"],
            )
            .unwrap_err();

        assert!(matches!(
            error,
            super::JavaScriptError::EventLoopLimit(1_000)
        ));
    }

    #[test]
    fn javascript_url_returns_string_completion_and_updates_document() {
        let runtime = JavaScriptRuntime::new(&RuntimeConfig::default()).unwrap();
        let mut document = lynx_core::Document {
            title: "Before".to_owned(),
            text: "Old text".to_owned(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        };

        let completion = runtime
            .execute_javascript_url(
                &mut document,
                "document.title = 'After'; document.body.innerText = 'New text'; '<p>Replacement</p>';",
            )
            .unwrap();

        assert_eq!(completion.as_deref(), Some("<p>Replacement</p>"));
        assert_eq!(document.title, "After");
        assert_eq!(document.text, "New text");
    }
}
