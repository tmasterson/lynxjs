use std::fs;

use lynx_core::{Document, Form, FormControl, FormControlKind, History, Link, Script};
use scraper::{Html, Selector};
use thiserror::Error;
use url::Url;

#[derive(Debug, Clone)]
pub struct Browser {
    client: reqwest::blocking::Client,
}

impl Browser {
    pub fn new() -> Result<Self, BrowserError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("lynx-rust/0.1")
            .cookie_store(true)
            .build()?;
        Ok(Self { client })
    }

    pub fn load(&self, address: &str) -> Result<Page, BrowserError> {
        let url = match Url::parse(address) {
            Ok(url) => url,
            Err(_) => {
                let path = fs::canonicalize(address)?;
                Url::from_file_path(path)
                    .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?
            }
        };
        self.load_page(&url)
    }

    pub fn load_source(&self, base: &Url, address: &str) -> Result<String, BrowserError> {
        let url = base
            .join(address)
            .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?;
        Ok(self.load_url(&url)?.source)
    }

    fn load_page(&self, url: &Url) -> Result<Page, BrowserError> {
        let response = self.load_url(url)?;
        Ok(Page {
            url: response.url,
            document: parse_html(&response.source),
        })
    }

    fn load_url(&self, url: &Url) -> Result<LoadedResponse, BrowserError> {
        match url.scheme() {
            "file" => Ok(LoadedResponse {
                url: url.clone(),
                source: fs::read_to_string(
                    url.to_file_path()
                        .map_err(|_| BrowserError::InvalidFileUrl(url.to_string()))?,
                )?,
            }),
            "http" | "https" => {
                let response = self.client.get(url.clone()).send()?.error_for_status()?;
                Ok(LoadedResponse {
                    url: response.url().clone(),
                    source: response.text()?,
                })
            }
            scheme => Err(BrowserError::UnsupportedScheme(scheme.to_owned())),
        }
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
                LoadedResponse {
                    url: response.url().clone(),
                    source: response.text()?,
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

    pub fn submit_form(&mut self, form_index: usize) -> Result<&Page, BrowserError> {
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
        let fields = form.fields().collect();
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
    source: String,
}

fn parse_html(source: &str) -> Document {
    let html = Html::parse_document(source);
    let mut document = Document::empty();

    document.title = first_text(&html, "title").unwrap_or_default();
    document.text = html
        .root_element()
        .text()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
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
        .filter_map(|element| {
            element
                .value()
                .attr("src")
                .map(|source| Script::External(source.to_owned()))
                .or_else(|| {
                    let source = element.text().collect::<String>();
                    (!source.trim().is_empty()).then_some(Script::Inline(source))
                })
        })
        .collect();

    document
}

fn form_controls(form: &scraper::ElementRef<'_>) -> Vec<FormControl> {
    let input = Selector::parse("input").expect("static CSS selector must be valid");
    let textarea = Selector::parse("textarea").expect("static CSS selector must be valid");
    let select = Selector::parse("select").expect("static CSS selector must be valid");

    let mut controls = form
        .select(&input)
        .map(|element| {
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
            FormControl {
                name: element.value().attr("name").unwrap_or_default().to_owned(),
                value: element.value().attr("value").unwrap_or_default().to_owned(),
                kind,
            }
        })
        .collect::<Vec<_>>();
    controls.extend(form.select(&textarea).map(|element| FormControl {
        name: element.value().attr("name").unwrap_or_default().to_owned(),
        value: element.text().collect::<String>(),
        kind: FormControlKind::TextArea,
    }));
    controls.extend(form.select(&select).map(|element| {
        let selected =
            Selector::parse("option[selected]").expect("static CSS selector must be valid");
        let options = Selector::parse("option").expect("static CSS selector must be valid");
        let option = element
            .select(&selected)
            .next()
            .or_else(|| element.select(&options).next());
        FormControl {
            name: element.value().attr("name").unwrap_or_default().to_owned(),
            value: option
                .as_ref()
                .map(|option| {
                    option
                        .value()
                        .attr("value")
                        .map(str::to_owned)
                        .unwrap_or_else(|| option.text().collect::<String>())
                })
                .unwrap_or_default(),
            kind: FormControlKind::Select,
        }
    }));
    controls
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
    #[error("unsupported form method: {0}")]
    UnsupportedFormMethod(String),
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

    use super::{parse_html, Browser, BrowserSession};
    use lynx_core::{FormControlKind, Script};

    #[test]
    fn parser_extracts_terminal_content_and_scripts() {
        let document = parse_html(
            "<title>Example</title><p>Hello <a href=\"/next\">next</a></p>\
             <script>document.title = 'changed'</script>",
        );

        assert_eq!(document.title, "Example");
        assert_eq!(document.links[0].href, "/next");
        assert_eq!(
            document.scripts,
            [Script::Inline("document.title = 'changed'".to_owned())]
        );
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
             <input type=\"hidden\" name=\"source\" value=\"test\"></form>",
        )
        .unwrap();
        fs::write(&result, "<title>Results</title><p>Found</p>").unwrap();

        let browser = Browser::new().unwrap();
        let mut session = BrowserSession::open(browser, index.to_str().unwrap()).unwrap();
        session
            .set_form_control_value(0, 0, "rust".to_owned())
            .unwrap();
        session.submit_form(0).unwrap();

        assert_eq!(session.current().document.title, "Results");
        assert_eq!(
            session.current().url.query_pairs().collect::<Vec<_>>(),
            [
                ("query".into(), "rust".into()),
                ("source".into(), "test".into())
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
                        "Set-Cookie: session=lynx; Path=/\r\n",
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
