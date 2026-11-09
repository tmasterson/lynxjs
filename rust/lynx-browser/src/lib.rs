use std::fs;

use lynx_core::{Document, Form, History, Link, Script};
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
        let source = self.load_url(&url)?;

        Ok(Page {
            url,
            document: parse_html(&source),
        })
    }

    pub fn load_source(&self, base: &Url, address: &str) -> Result<String, BrowserError> {
        let url = base
            .join(address)
            .map_err(|_| BrowserError::InvalidAddress(address.to_owned()))?;
        self.load_url(&url)
    }

    fn load_url(&self, url: &Url) -> Result<String, BrowserError> {
        match url.scheme() {
            "file" => {
                Ok(fs::read_to_string(url.to_file_path().map_err(|_| {
                    BrowserError::InvalidFileUrl(url.to_string())
                })?)?)
            }
            "http" | "https" => Ok(self
                .client
                .get(url.clone())
                .send()?
                .error_for_status()?
                .text()?),
            scheme => Err(BrowserError::UnsupportedScheme(scheme.to_owned())),
        }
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
        let source = self.browser.load_url(&url)?;
        self.history.push(Page {
            url,
            document: parse_html(&source),
        });

        Ok(self.current())
    }

    pub fn back(&mut self) -> Option<&Page> {
        self.history.back()
    }
}

#[derive(Debug, Clone)]
pub struct Page {
    pub url: Url,
    pub document: Document,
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
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{parse_html, Browser, BrowserSession};
    use lynx_core::Script;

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

        fs::remove_file(index).unwrap();
        fs::remove_file(next).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
