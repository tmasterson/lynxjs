// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::collections::HashMap;
use std::fs;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use encoding_rs::{Encoding, UTF_8};
use lynx_core::{Document, Form, FormControl, FormControlKind, History, Link, Script};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};
use scraper::{node::Node, ElementRef, Html, Selector};
use thiserror::Error;
use url::Url;

#[derive(Debug, Clone)]
pub struct Browser {
    client: reqwest::blocking::Client,
    cookie_store: Arc<CookieStoreMutex>,
    cookie_file: Option<PathBuf>,
}

impl Browser {
    pub fn new() -> Result<Self, BrowserError> {
        Self::with_cookie_file(None)
    }

    pub fn with_cookie_file(cookie_file: Option<&Path>) -> Result<Self, BrowserError> {
        let cookie_file = cookie_file.map(Path::to_owned);
        let store = match cookie_file.as_deref() {
            Some(path) if path.exists() => {
                let reader = BufReader::new(fs::File::open(path)?);
                cookie_store::serde::json::load(reader)
                    .map_err(|error| BrowserError::CookieStore(error.to_string()))?
            }
            _ => CookieStore::new(None),
        };
        let cookie_store = Arc::new(CookieStoreMutex::new(store));
        let client = reqwest::blocking::Client::builder()
            .user_agent("lynx-rust/0.1")
            .cookie_provider(Arc::clone(&cookie_store))
            .build()?;
        Ok(Self {
            client,
            cookie_store,
            cookie_file,
        })
    }

    pub fn persist_cookies(&self) -> Result<(), BrowserError> {
        let Some(path) = &self.cookie_file else {
            return Ok(());
        };
        let file = fs::File::create(path)?;
        let mut writer = BufWriter::new(file);
        let store = self
            .cookie_store
            .lock()
            .map_err(|error| BrowserError::CookieStore(error.to_string()))?;
        cookie_store::serde::json::save(&store, &mut writer)
            .map_err(|error| BrowserError::CookieStore(error.to_string()))?;
        writer.flush()?;

        Ok(())
    }

    pub fn load(&self, address: &str) -> Result<Page, BrowserError> {
        let url = if Path::new(address).is_absolute() {
            let path = fs::canonicalize(address)?;
            Url::from_file_path(path)
                .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?
        } else {
            match Url::parse(address) {
                Ok(url) => url,
                Err(_) => {
                    let path = fs::canonicalize(address)?;
                    Url::from_file_path(path)
                        .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?
                }
            }
        };
        self.load_page(&url)
    }

    pub fn load_source(&self, base: &Url, address: &str) -> Result<String, BrowserError> {
        Ok(self.load_source_response(base, address)?.source)
    }

    pub fn load_source_response(
        &self,
        base: &Url,
        address: &str,
    ) -> Result<SourceResponse, BrowserError> {
        self.load_source_response_with_request(base, address, "GET", None, &HashMap::new())
    }

    pub fn load_source_response_with_request(
        &self,
        base: &Url,
        address: &str,
        method: &str,
        body: Option<&str>,
        headers: &HashMap<String, String>,
    ) -> Result<SourceResponse, BrowserError> {
        let url = base
            .join(address)
            .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?;
        let response = if url.scheme() == "file"
            && method.eq_ignore_ascii_case("GET")
            && body.is_none()
            && headers.is_empty()
        {
            self.load_url(&url)?
        } else {
            if !matches!(url.scheme(), "http" | "https") {
                return Err(BrowserError::UnsupportedFormMethod(method.to_owned()));
            }
            let method = method
                .parse()
                .map_err(|_| BrowserError::UnsupportedFormMethod(method.to_owned()))?;
            let mut request = self.client.request(method, url);
            let mut request_headers = HeaderMap::new();
            for (name, value) in headers {
                let name = HeaderName::try_from(name)
                    .map_err(|_| BrowserError::InvalidAddress(name.clone()))?;
                let value = HeaderValue::try_from(value)
                    .map_err(|_| BrowserError::InvalidAddress(value.clone()))?;
                request_headers.insert(name, value);
            }
            request = request.headers(request_headers);
            if let Some(body) = body {
                request = request.body(body.to_owned());
            }
            let response = request.send()?;
            let charset = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(charset_from_content_type)
                .map(str::to_owned);
            LoadedResponse {
                url: response.url().clone(),
                status: response.status().as_u16(),
                headers: response_headers(&response),
                source: decode_html(&response.bytes()?, charset.as_deref()),
            }
        };
        Ok(SourceResponse {
            url: response.url,
            status: response.status,
            headers: response.headers,
            source: response.source,
        })
    }

    fn load_page(&self, url: &Url) -> Result<Page, BrowserError> {
        let response = self.load_url(url)?;
        Ok(Page {
            url: response.url,
            document: parse_html(&response.source),
        })
    }

    fn load_url(&self, url: &Url) -> Result<LoadedResponse, BrowserError> {
        let protocol: &dyn Protocol = match url.scheme() {
            "file" => &FileProtocol,
            "http" | "https" => &HttpProtocol,
            scheme => return Err(BrowserError::UnsupportedScheme(scheme.to_owned())),
        };
        protocol.load(self, url)
    }

    fn submit(
        &self,
        url: &Url,
        method: &str,
        fields: Vec<(&str, &str)>,
    ) -> Result<Page, BrowserError> {
        let mut url = url.clone();
        let response = match method {
            "GET" => {
                url.set_query(None);
                let mut query = url.query_pairs_mut();
                for (name, value) in fields {
                    query.append_pair(name, value);
                }
                drop(query);
                self.load_url(&url)?
            }
            "POST" if matches!(url.scheme(), "http" | "https") => {
                let response = self
                    .client
                    .post(url.clone())
                    .form(&fields)
                    .send()?
                    .error_for_status()?;
                let charset = response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(charset_from_content_type)
                    .map(str::to_owned);
                LoadedResponse {
                    url: response.url().clone(),
                    status: response.status().as_u16(),
                    headers: response_headers(&response),
                    source: decode_html(&response.bytes()?, charset.as_deref()),
                }
            }
            "POST" => return Err(BrowserError::UnsupportedFormMethod(method.to_owned())),
            _ => return Err(BrowserError::UnsupportedFormMethod(method.to_owned())),
        };

        Ok(Page {
            url: response.url,
            document: parse_html(&response.source),
        })
    }
}

#[derive(Debug, Clone)]
pub struct BrowserSession {
    browser: Browser,
    history: History<Page>,
}

impl BrowserSession {
    pub fn open(browser: Browser, address: &str) -> Result<Self, BrowserError> {
        let page = browser.load(address)?;
        Ok(Self {
            browser,
            history: History::new(page),
        })
    }

    pub fn current(&self) -> &Page {
        self.history.current()
    }

    pub fn current_mut(&mut self) -> &mut Page {
        self.history.current_mut()
    }

    pub fn replace_current_document(&mut self, source: &str) -> &Page {
        self.current_mut().document = parse_html(source);
        self.current()
    }

    pub fn follow_link(&mut self, link_index: usize) -> Result<&Page, BrowserError> {
        let href = self
            .current()
            .document
            .links
            .get(link_index)
            .ok_or(BrowserError::MissingLink(link_index))?
            .href
            .clone();
        let url = self
            .current()
            .url
            .join(&href)
            .map_err(|_| BrowserError::InvalidAddress(href))?;
        self.history.push(self.browser.load_page(&url)?);

        Ok(self.current())
    }

    pub fn back(&mut self) -> Option<&Page> {
        self.history.back()
    }

    pub fn forward(&mut self) -> Option<&Page> {
        self.history.forward()
    }

    pub fn reload(&mut self) -> Result<&Page, BrowserError> {
        let url = self.current().url.clone();
        self.history.replace_current(self.browser.load_page(&url)?);

        Ok(self.current())
    }

    pub fn set_form_control_value(
        &mut self,
        form_index: usize,
        control_index: usize,
        value: String,
    ) -> Result<&Page, BrowserError> {
        let form = self
            .current_mut()
            .document
            .forms
            .get_mut(form_index)
            .ok_or(BrowserError::MissingForm(form_index))?;
        let control =
            form.controls
                .get_mut(control_index)
                .ok_or(BrowserError::MissingFormControl {
                    form_index,
                    control_index,
                })?;
        if !control.is_editable() {
            return Err(BrowserError::FormControlNotEditable {
                form_index,
                control_index,
            });
        }
        control.value = value;

        Ok(self.current())
    }

    pub fn activate_form_control(
        &mut self,
        form_index: usize,
        control_index: usize,
    ) -> Result<&Page, BrowserError> {
        let form = self
            .current_mut()
            .document
            .forms
            .get_mut(form_index)
            .ok_or(BrowserError::MissingForm(form_index))?;
        let control =
            form.controls
                .get_mut(control_index)
                .ok_or(BrowserError::MissingFormControl {
                    form_index,
                    control_index,
                })?;
        match &mut control.kind {
            FormControlKind::Checkbox { checked } => *checked = !*checked,
            FormControlKind::Select { options } => {
                let selected = options
                    .iter()
                    .position(|option| option == &control.value)
                    .map_or(0, |index| (index + 1) % options.len());
                control.value = options.get(selected).cloned().ok_or(
                    BrowserError::FormControlNotActivatable {
                        form_index,
                        control_index,
                    },
                )?;
            }
            _ => {
                return Err(BrowserError::FormControlNotActivatable {
                    form_index,
                    control_index,
                });
            }
        }

        Ok(self.current())
    }

    pub fn submit_form(
        &mut self,
        form_index: usize,
        submit_control: Option<usize>,
    ) -> Result<&Page, BrowserError> {
        let form = self
            .current()
            .document
            .forms
            .get(form_index)
            .ok_or(BrowserError::MissingForm(form_index))?;
        let url = self
            .current()
            .url
            .join(&form.action)
            .map_err(|_| BrowserError::InvalidAddress(form.action.clone()))?;
        let fields = form.fields_with_submit(submit_control).collect();
        let page = self.browser.submit(&url, &form.method, fields)?;
        self.history.push(page);

        Ok(self.current())
    }
}

#[derive(Debug, Clone)]
pub struct Page {
    pub url: Url,
    pub document: Document,
}

struct LoadedResponse {
    url: Url,
    status: u16,
    headers: HashMap<String, String>,
    source: String,
}

#[derive(Debug, Clone)]
pub struct SourceResponse {
    pub url: Url,
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub source: String,
}

trait Protocol {
    fn load(&self, browser: &Browser, url: &Url) -> Result<LoadedResponse, BrowserError>;
}

struct FileProtocol;

impl Protocol for FileProtocol {
    fn load(&self, _browser: &Browser, url: &Url) -> Result<LoadedResponse, BrowserError> {
        Ok(LoadedResponse {
            url: url.clone(),
            status: 200,
            headers: HashMap::new(),
            source: decode_html(
                &fs::read(
                    url.to_file_path()
                        .map_err(|_| BrowserError::InvalidFileUrl(url.to_string()))?,
                )?,
                None,
            ),
        })
    }
}

struct HttpProtocol;

impl Protocol for HttpProtocol {
    fn load(&self, browser: &Browser, url: &Url) -> Result<LoadedResponse, BrowserError> {
        let response = browser.client.get(url.clone()).send()?.error_for_status()?;
        let charset = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(charset_from_content_type)
            .map(str::to_owned);
        Ok(LoadedResponse {
            url: response.url().clone(),
            status: response.status().as_u16(),
            headers: response_headers(&response),
            source: decode_html(&response.bytes()?, charset.as_deref()),
        })
    }
}

fn response_headers(response: &reqwest::blocking::Response) -> HashMap<String, String> {
    response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect()
}

fn parse_html(source: &str) -> Document {
    let html = Html::parse_document(source);
    let mut document = Document::empty();

    document.title = first_text(&html, "title").unwrap_or_default();
    document.text = visible_text(&html);
    document.links = select(&html, "a")
        .into_iter()
        .map(|element| Link {
            text: element
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_owned(),
            href: element.value().attr("href").unwrap_or_default().to_owned(),
        })
        .filter(|link| !link.href.is_empty())
        .collect();
    document.forms = select(&html, "form")
        .into_iter()
        .map(|element| Form {
            action: element
                .value()
                .attr("action")
                .unwrap_or_default()
                .to_owned(),
            method: element
                .value()
                .attr("method")
                .unwrap_or("GET")
                .to_ascii_uppercase(),
            controls: form_controls(&element),
        })
        .collect();
    document.scripts = select(&html, "script")
        .into_iter()
        .filter(|element| is_supported_script(element))
        .filter(|element| element.value().attr("async").is_none())
        .filter_map(|element| {
            element
                .value()
                .attr("src")
                .map(|source| Script::External {
                    source: source.to_owned(),
                    deferred: element.value().attr("defer").is_some(),
                })
                .or_else(|| {
                    let source = element.text().collect::<String>();
                    (!source.trim().is_empty()).then_some(Script::Inline(source))
                })
        })
        .collect();

    document
}

fn is_supported_script(element: &ElementRef<'_>) -> bool {
    let Some(script_type) = element.value().attr("type") else {
        return true;
    };
    let script_type = script_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    script_type.is_empty()
        || matches!(
            script_type.as_str(),
            "application/ecmascript"
                | "application/javascript"
                | "application/x-javascript"
                | "text/ecmascript"
                | "text/javascript"
        )
}

fn visible_text(html: &Html) -> String {
    let body = select(html, "body")
        .into_iter()
        .next()
        .unwrap_or_else(|| html.root_element());
    let mut text = VisibleText::default();
    collect_visible_text(body, &mut text);
    text.finish()
}

fn collect_visible_text(element: ElementRef<'_>, text: &mut VisibleText) {
    for child in element.children() {
        match child.value() {
            Node::Text(content) => text.push_text(content),
            Node::Element(child_element)
                if matches!(
                    child_element.name.local.as_ref(),
                    "head" | "script" | "style" | "template"
                ) => {}
            Node::Element(_) => {
                if let Some(child_element) = ElementRef::wrap(child) {
                    let name = child_element.value().name();
                    match name {
                        "br" => text.break_line(),
                        "img" => {
                            let label = child_element.value().attr("alt").unwrap_or("image");
                            text.push_label(&format!("[image: {label}]"));
                        }
                        "li" => {
                            text.break_line();
                            text.push_label("* ");
                            collect_visible_text(child_element, text);
                            text.break_line();
                        }
                        "td" | "th" => {
                            if !text.is_empty() {
                                text.push_label(" | ");
                            }
                            collect_visible_text(child_element, text);
                        }
                        name if is_block_element(name) => {
                            text.break_line();
                            collect_visible_text(child_element, text);
                            text.break_line();
                        }
                        _ => collect_visible_text(child_element, text),
                    }
                }
            }
            _ => {}
        }
    }
}

fn is_block_element(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "caption"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tr"
            | "ul"
    )
}

#[derive(Default)]
struct VisibleText {
    lines: Vec<String>,
    line: String,
    pending_space: bool,
}

impl VisibleText {
    fn push_text(&mut self, text: &str) {
        let leading_space = text.starts_with(char::is_whitespace);
        let trailing_space = text.ends_with(char::is_whitespace);
        let content = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if content.is_empty() {
            self.pending_space |= leading_space || trailing_space;
            return;
        }
        if !self.line.is_empty() && (self.pending_space || leading_space) {
            self.line.push(' ');
        }
        self.line.push_str(&content);
        self.pending_space = trailing_space;
    }

    fn push_label(&mut self, label: &str) {
        if !self.line.is_empty() && self.pending_space {
            self.line.push(' ');
        }
        self.line.push_str(label);
        self.pending_space = false;
    }

    fn break_line(&mut self) {
        self.pending_space = false;
        if !self.line.is_empty() {
            self.lines.push(std::mem::take(&mut self.line));
        }
    }

    fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    fn finish(mut self) -> String {
        self.break_line();
        self.lines.join("\n")
    }
}

fn decode_html(bytes: &[u8], header_charset: Option<&str>) -> String {
    let bom = Encoding::for_bom(bytes);
    let bom_length = bom.map_or(0, |(_, length)| length);
    let bytes = &bytes[bom_length..];
    let encoding = bom
        .map(|(encoding, _)| encoding)
        .or_else(|| {
            header_charset
                .and_then(|label| Encoding::for_label(label.trim().as_bytes()))
                .or_else(|| {
                    meta_charset(bytes).and_then(|label| Encoding::for_label(label.as_bytes()))
                })
        })
        .unwrap_or(UTF_8);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

fn charset_from_content_type(content_type: &str) -> Option<&str> {
    content_type
        .split(';')
        .skip(1)
        .find_map(|parameter| {
            let (name, value) = parameter.trim().split_once('=')?;
            name.eq_ignore_ascii_case("charset").then_some(value)
        })
        .map(|charset| charset.trim().trim_matches('"').trim_matches('\''))
}

fn meta_charset(bytes: &[u8]) -> Option<String> {
    let source = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let charset = source.find("charset=")? + "charset=".len();
    let value = &source[charset..];
    let value = value.trim_start();
    let value = value.strip_prefix(['"', '\'']).unwrap_or(value);
    let end = value
        .find(|character: char| {
            character.is_whitespace() || matches!(character, '"' | '\'' | ';' | '>')
        })
        .unwrap_or(value.len());
    (!value[..end].is_empty()).then_some(value[..end].to_owned())
}

fn form_controls(form: &scraper::ElementRef<'_>) -> Vec<FormControl> {
    form.descendants()
        .filter_map(ElementRef::wrap)
        .filter_map(|element| match element.value().name() {
            "input" => {
                let input_type = element
                    .value()
                    .attr("type")
                    .unwrap_or("text")
                    .to_ascii_lowercase();
                let kind = match input_type.as_str() {
                    "hidden" => FormControlKind::Hidden,
                    "checkbox" => FormControlKind::Checkbox {
                        checked: element.value().attr("checked").is_some(),
                    },
                    "submit" | "image" | "button" | "reset" => FormControlKind::Submit,
                    _ => FormControlKind::Text,
                };
                Some(FormControl {
                    name: element.value().attr("name").unwrap_or_default().to_owned(),
                    value: element.value().attr("value").unwrap_or_default().to_owned(),
                    kind,
                })
            }
            "textarea" => Some(FormControl {
                name: element.value().attr("name").unwrap_or_default().to_owned(),
                value: element.text().collect::<String>(),
                kind: FormControlKind::TextArea,
            }),
            "select" => {
                let options = element
                    .children()
                    .filter_map(ElementRef::wrap)
                    .filter(|option| option.value().name() == "option")
                    .map(|option| {
                        option
                            .value()
                            .attr("value")
                            .map(str::to_owned)
                            .unwrap_or_else(|| option.text().collect::<String>())
                    })
                    .collect::<Vec<_>>();
                let value = element
                    .children()
                    .filter_map(ElementRef::wrap)
                    .find(|option| {
                        option.value().name() == "option"
                            && option.value().attr("selected").is_some()
                    })
                    .or_else(|| {
                        element
                            .children()
                            .filter_map(ElementRef::wrap)
                            .find(|option| option.value().name() == "option")
                    })
                    .map(|option| {
                        option
                            .value()
                            .attr("value")
                            .map(str::to_owned)
                            .unwrap_or_else(|| option.text().collect::<String>())
                    })
                    .unwrap_or_default();
                Some(FormControl {
                    name: element.value().attr("name").unwrap_or_default().to_owned(),
                    value,
                    kind: FormControlKind::Select { options },
                })
            }
            _ => None,
        })
        .collect()
}

fn first_text(html: &Html, selector: &str) -> Option<String> {
    select(html, selector)
        .into_iter()
        .next()
        .map(|element| element.text().collect::<String>().trim().to_owned())
}

fn select<'a>(html: &'a Html, selector: &str) -> Vec<scraper::ElementRef<'a>> {
    let selector = Selector::parse(selector).expect("static CSS selectors must be valid");
    html.select(&selector).collect()
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("invalid address: {0}")]
    InvalidAddress(String),
    #[error("invalid file URL: {0}")]
    InvalidFileUrl(String),
    #[error("unsupported URL scheme: {0}")]
    UnsupportedScheme(String),
    #[error("link {0} does not exist in the current document")]
    MissingLink(usize),
    #[error("form {0} does not exist in the current document")]
    MissingForm(usize),
    #[error("control {control_index} does not exist in form {form_index}")]
    MissingFormControl {
        form_index: usize,
        control_index: usize,
    },
    #[error("control {control_index} in form {form_index} is not editable")]
    FormControlNotEditable {
        form_index: usize,
        control_index: usize,
    },
    #[error("control {control_index} in form {form_index} cannot be activated")]
    FormControlNotActivatable {
        form_index: usize,
        control_index: usize,
    },
    #[error("unsupported form method: {0}")]
    UnsupportedFormMethod(String),
    #[error("cookie store error: {0}")]
    CookieStore(String),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::{decode_html, parse_html, Browser, BrowserSession};
    use lynx_core::{FormControlKind, Script};

    #[test]
    fn parser_extracts_terminal_content_and_scripts() {
        let document = parse_html(
            "<title>Example</title><p>Hello <a href=\"/next\">next</a></p>\
             <script>document.title = 'changed'</script>",
        );

        assert_eq!(document.title, "Example");
        assert_eq!(document.text, "Hello next");
        assert_eq!(document.links[0].href, "/next");
        assert_eq!(
            document.scripts,
            [Script::Inline("document.title = 'changed'".to_owned())]
        );
    }

    #[test]
    fn parser_excludes_non_rendered_script_and_style_text() {
        let document = parse_html(
            "<title>Metadata</title><body>Visible<style>.hidden { display: none; }</style>\
             <script>document.body.innerText = 'changed'</script><template>Ignored</template>\
             <p>Text</p></body>",
        );

        assert_eq!(document.text, "Visible\nText");
        assert_eq!(
            document.scripts,
            [Script::Inline(
                "document.body.innerText = 'changed'".to_owned()
            )]
        );
    }

    #[test]
    fn parser_discovers_only_supported_classic_scripts() {
        let document = parse_html(
            "<script>default()</script>\
             <script type=\"text/javascript; charset=utf-8\">text()</script>\
             <script type=\"application/json\">{\"data\":true}</script>\
             <script type=\"module\">module()</script>\
             <script async src=\"async.js\"></script>\
             <script type=\"application/javascript\" src=\"external.js\"></script>\
             <script src=\"deferred.js\" defer></script>",
        );

        assert_eq!(
            document.scripts,
            [
                Script::Inline("default()".to_owned()),
                Script::Inline("text()".to_owned()),
                Script::External {
                    source: "external.js".to_owned(),
                    deferred: false,
                },
                Script::External {
                    source: "deferred.js".to_owned(),
                    deferred: true,
                },
            ]
        );
    }

    #[test]
    fn parser_preserves_semantic_boundaries_and_image_labels() {
        let document = parse_html(
            "<h1>Heading</h1><p>First <strong>paragraph</strong>.</p>\
             <ul><li>one</li><li>two <img alt=\"diagram\"></li></ul>\
             <p>After<br>break",
        );

        assert_eq!(
            document.text,
            "Heading\nFirst paragraph.\n* one\n* two [image: diagram]\nAfter\nbreak"
        );
    }

    #[test]
    fn browser_decodes_local_meta_charset() {
        let directory =
            std::env::temp_dir().join(format!("lynx-rust-browser-charset-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let page = directory.join("latin1.html");
        fs::write(
            &page,
            b"<meta charset=\"windows-1252\"><title>Caf\xe9</title><p>Cr\xe8me</p>",
        )
        .unwrap();

        let browser = Browser::new().unwrap();
        let page = browser.load(page.to_str().unwrap()).unwrap();

        assert_eq!(page.document.title, "Café");
        assert_eq!(page.document.text, "Crème");

        fs::remove_file(page.url.to_file_path().unwrap()).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn browser_decodes_http_content_type_charset() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
            }
            let body = b"<title>Caf\xe9</title><p>Cr\xe8me</p>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=iso-8859-1\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });

        let browser = Browser::new().unwrap();
        let page = browser.load(&format!("http://{address}/latin1")).unwrap();

        assert_eq!(page.document.title, "Café");
        assert_eq!(page.document.text, "Crème");
        server.join().unwrap();
    }

    #[test]
    fn mediated_request_preserves_http_error_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
            }
            let body = b"missing";
            let response = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\
                 Content-Type: text/plain\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });

        let browser = Browser::new().unwrap();
        let base = url::Url::parse(&format!("http://{address}/index")).unwrap();
        let response = browser
            .load_source_response_with_request(
                &base,
                "/missing",
                "GET",
                None,
                &std::collections::HashMap::new(),
            )
            .unwrap();

        assert_eq!(response.status, 404);
        assert_eq!(response.source, "missing");
        server.join().unwrap();
    }

    #[test]
    fn byte_order_mark_overrides_declared_charset() {
        let text = decode_html(b"\xef\xbb\xbfCaf\xc3\xa9", Some("iso-8859-1"));

        assert_eq!(text, "Café");
    }

    #[test]
    fn session_follows_relative_file_links_and_returns_to_history() {
        let directory =
            std::env::temp_dir().join(format!("lynx-rust-browser-session-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let index = directory.join("index.html");
        let next = directory.join("next.html");
        fs::write(&index, "<title>Index</title><a href=\"next.html\">Next</a>").unwrap();
        fs::write(&next, "<title>Next</title><p>Second page</p>").unwrap();

        let browser = Browser::new().unwrap();
        let mut session = BrowserSession::open(browser, index.to_str().unwrap()).unwrap();
        assert_eq!(session.current().document.title, "Index");

        session.follow_link(0).unwrap();
        assert_eq!(session.current().document.title, "Next");
        assert_eq!(session.back().unwrap().document.title, "Index");
        assert_eq!(session.forward().unwrap().document.title, "Next");

        fs::remove_file(index).unwrap();
        fs::remove_file(next).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn parser_extracts_successful_form_controls() {
        let document = parse_html(
            "<form action=\"/find\" method=\"get\">\
             <input name=\"query\" value=\"lynx\">\
             <input type=\"hidden\" name=\"source\" value=\"test\">\
             <input type=\"checkbox\" name=\"images\" value=\"yes\" checked>\
             <input type=\"checkbox\" name=\"cookies\" value=\"yes\">\
             <textarea name=\"notes\">hello</textarea>\
             <select name=\"mode\"><option value=\"long\">Long</option>\
             <option value=\"brief\" selected>Brief</option></select>\
             <input type=\"submit\" name=\"submit\" value=\"Search\">\
             </form>",
        );
        let form = &document.forms[0];

        assert_eq!(form.action, "/find");
        assert_eq!(form.controls[0].kind, FormControlKind::Text);
        assert_eq!(
            form.controls[5].kind,
            FormControlKind::Select {
                options: vec!["long".to_owned(), "brief".to_owned()]
            }
        );
        assert_eq!(
            form.fields().collect::<Vec<_>>(),
            [
                ("query", "lynx"),
                ("source", "test"),
                ("images", "yes"),
                ("notes", "hello"),
                ("mode", "brief"),
            ]
        );
    }

    #[test]
    fn parser_preserves_form_control_document_order() {
        let document = parse_html(
            "<form><input name=\"first\"><select name=\"mode\">\
             <option value=\"one\">One</option></select>\
             <textarea name=\"notes\">text</textarea><input name=\"last\"></form>",
        );
        let controls = &document.forms[0].controls;

        assert_eq!(
            controls
                .iter()
                .map(|control| control.name.as_str())
                .collect::<Vec<_>>(),
            ["first", "mode", "notes", "last"]
        );
        assert!(matches!(controls[1].kind, FormControlKind::Select { .. }));
        assert!(matches!(controls[2].kind, FormControlKind::TextArea));
    }

    #[test]
    fn session_submits_get_forms_with_successful_fields() {
        let directory =
            std::env::temp_dir().join(format!("lynx-rust-browser-form-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let index = directory.join("index.html");
        let result = directory.join("result.html");
        fs::write(
            &index,
            "<title>Index</title><form action=\"result.html\" method=\"get\">\
             <input name=\"query\" value=\"lynx\">\
             <input type=\"checkbox\" name=\"images\" value=\"yes\">\
             <input type=\"hidden\" name=\"source\" value=\"test\">\
             <select name=\"mode\"><option value=\"long\">Long</option>\
             <option value=\"brief\">Brief</option></select>\
             <input type=\"submit\" name=\"action\" value=\"Search\"></form>",
        )
        .unwrap();
        fs::write(&result, "<title>Results</title><p>Found</p>").unwrap();

        let browser = Browser::new().unwrap();
        let mut session = BrowserSession::open(browser, index.to_str().unwrap()).unwrap();
        session
            .set_form_control_value(0, 0, "rust".to_owned())
            .unwrap();
        session.activate_form_control(0, 1).unwrap();
        session.activate_form_control(0, 3).unwrap();
        session.submit_form(0, Some(4)).unwrap();

        assert_eq!(session.current().document.title, "Results");
        assert_eq!(
            session.current().url.query_pairs().collect::<Vec<_>>(),
            [
                ("query".into(), "rust".into()),
                ("images".into(), "yes".into()),
                ("source".into(), "test".into()),
                ("mode".into(), "brief".into()),
                ("action".into(), "Search".into())
            ]
        );

        fs::remove_file(index).unwrap();
        fs::remove_file(result).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn reload_replaces_the_current_page_without_losing_back_history() {
        let directory =
            std::env::temp_dir().join(format!("lynx-rust-browser-reload-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let index = directory.join("index.html");
        let next = directory.join("next.html");
        fs::write(&index, "<title>Index</title><a href=\"next.html\">Next</a>").unwrap();
        fs::write(&next, "<title>Before reload</title>").unwrap();

        let browser = Browser::new().unwrap();
        let mut session = BrowserSession::open(browser, index.to_str().unwrap()).unwrap();
        session.follow_link(0).unwrap();
        fs::write(&next, "<title>After reload</title>").unwrap();

        session.reload().unwrap();
        assert_eq!(session.current().document.title, "After reload");
        assert_eq!(session.back().unwrap().document.title, "Index");

        fs::remove_file(index).unwrap();
        fs::remove_file(next).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn browser_retains_http_cookies_across_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for request_number in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let mut has_session_cookie = false;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if line
                        .to_ascii_lowercase()
                        .starts_with("cookie: session=lynx")
                    {
                        has_session_cookie = true;
                    }
                }

                let (headers, body) = if request_number == 0 {
                    (
                        "Set-Cookie: session=lynx; Max-Age=3600; Path=/\r\n",
                        "<title>Cookie set</title>",
                    )
                } else if has_session_cookie {
                    ("", "<title>Cookie returned</title>")
                } else {
                    ("", "<title>Cookie missing</title>")
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\n{headers}Content-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let browser = Browser::new().unwrap();
        browser.load(&format!("http://{address}/set")).unwrap();
        let page = browser.load(&format!("http://{address}/check")).unwrap();

        assert_eq!(page.document.title, "Cookie returned");
        server.join().unwrap();
    }

    #[test]
    fn browser_persists_cookies_when_configured() {
        let directory = std::env::temp_dir().join(format!(
            "lynx-rust-browser-persistent-cookies-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let cookie_file = directory.join("cookies.json");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for request_number in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut has_session_cookie = false;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if line
                        .to_ascii_lowercase()
                        .starts_with("cookie: session=lynx")
                    {
                        has_session_cookie = true;
                    }
                }

                let (headers, body) = if request_number == 0 {
                    (
                        "Set-Cookie: session=lynx; Max-Age=3600; Path=/\r\n",
                        "<title>Cookie set</title>",
                    )
                } else if has_session_cookie {
                    ("", "<title>Cookie returned</title>")
                } else {
                    ("", "<title>Cookie missing</title>")
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\n{headers}Content-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let first = Browser::with_cookie_file(Some(&cookie_file)).unwrap();
        first.load(&format!("http://{address}/set")).unwrap();
        first.persist_cookies().unwrap();
        drop(first);

        let second = Browser::with_cookie_file(Some(&cookie_file)).unwrap();
        let page = second.load(&format!("http://{address}/check")).unwrap();

        assert_eq!(page.document.title, "Cookie returned");
        server.join().unwrap();
        fs::remove_file(cookie_file).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn redirects_set_the_page_base_for_relative_links() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for request_number in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                }

                let response = match request_number {
                    0 => "HTTP/1.1 302 Found\r\nLocation: /nested/index.html\r\n\
                          Content-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned(),
                    1 => {
                        assert!(request_line.starts_with("GET /nested/index.html "));
                        let body = "<title>Redirected</title><a href=\"next.html\">Next</a>";
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\
                             Connection: close\r\n\r\n{body}",
                            body.len()
                        )
                    }
                    2 => {
                        assert!(request_line.starts_with("GET /nested/next.html "));
                        let body = "<title>Relative target</title>";
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\
                             Connection: close\r\n\r\n{body}",
                            body.len()
                        )
                    }
                    _ => unreachable!(),
                };
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let browser = Browser::new().unwrap();
        let mut session =
            BrowserSession::open(browser, &format!("http://{address}/redirect")).unwrap();
        assert_eq!(session.current().url.path(), "/nested/index.html");

        session.follow_link(0).unwrap();
        assert_eq!(session.current().document.title, "Relative target");
        assert_eq!(session.current().url.path(), "/nested/next.html");
        server.join().unwrap();
    }
}
