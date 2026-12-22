// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{ArgAction, Parser};
use lynx_browser::{Browser, BrowserSession, Page};
use lynx_core::RuntimeConfig;
use lynx_js::{
    JavaScriptFetchRequest, JavaScriptFetchResponse, JavaScriptFetcher, JavaScriptRuntime,
};
use lynx_terminal::Navigation;
use url::Url;

#[derive(Debug, Parser)]
#[command(about = "Rust implementation of the Lynx terminal browser")]
struct Arguments {
    #[arg(value_name = "URL_OR_PATH")]
    address: String,
    #[arg(
        long,
        conflicts_with = "no_javascript",
        help = "Enable JavaScript for this session"
    )]
    javascript: bool,
    #[arg(
        long,
        action = ArgAction::SetTrue,
        conflicts_with = "javascript",
        help = "Disable JavaScript for this session"
    )]
    no_javascript: bool,
    #[arg(long, help = "Allow HTTP(S) scripts when JavaScript is enabled")]
    javascript_network: bool,
    #[arg(long, value_name = "PATH", help = "Read site configuration from PATH")]
    config: Option<PathBuf>,
    #[arg(long, value_name = "PATH", help = "Read user configuration from PATH")]
    user_config: Option<PathBuf>,
    #[arg(
        long,
        value_name = "PATH",
        help = "Persist HTTP cookies as JSON at PATH"
    )]
    cookie_file: Option<PathBuf>,
    #[arg(long, help = "Print the rendered text rather than opening curses")]
    dump: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lynx-rust: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = Arguments::parse();
    let config = load_config(&arguments)?;

    let browser = Browser::with_cookie_file(arguments.cookie_file.as_deref())?;
    let mut session = BrowserSession::open(browser.clone(), &arguments.address)?;
    let mut origin_storage = HashMap::<String, OriginStorage>::new();
    prepare_page(
        session.current_mut(),
        &browser,
        &config,
        &mut origin_storage,
    )?;
    browser.persist_cookies()?;

    if arguments.dump {
        println!("{}", session.current().document.text);
        return Ok(());
    }

    fn load_config(arguments: &Arguments) -> Result<RuntimeConfig, Box<dyn std::error::Error>> {
        let mut config = RuntimeConfig::default();
        let site_config = arguments.config.as_deref().unwrap_or(Path::new("lynx.cfg"));
        if arguments.config.is_some() || site_config.exists() {
            config.load_lynx_cfg(site_config)?;
        }

        let user_config = match &arguments.user_config {
            Some(path) => Some(path.clone()),
            None => std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".lynxrc")),
        };
        if let Some(path) = user_config {
            if arguments.user_config.is_some() || path.exists() {
                config.load_user_config(&path)?;
            }
        }

        config
            .apply_javascript_environment(std::env::var("LYNX_RUST_JAVASCRIPT").ok().as_deref())?;
        config.apply_javascript_network_environment(
            std::env::var("LYNX_RUST_JAVASCRIPT_NETWORK")
                .ok()
                .as_deref(),
        )?;
        if arguments.javascript {
            config.javascript_enabled = true;
        }
        if arguments.no_javascript {
            config.javascript_enabled = false;
        }
        if arguments.javascript_network {
            config.javascript_network_enabled = true;
        }

        Ok(config)
    }

    lynx_terminal::show(session.current().document.clone(), move |navigation| {
        let prepare_document = match navigation {
            Navigation::FollowLink(index) => {
                let href = session
                    .current()
                    .document
                    .links
                    .get(index)
                    .ok_or_else(|| format!("link {index} does not exist in the current document"))?
                    .href
                    .clone();
                if let Some(source) = javascript_url_source(&href) {
                    if !config.javascript_enabled {
                        return Err("JavaScript is disabled".to_owned());
                    }
                    let origin = origin_key(&session.current().url);
                    let storage = origin_storage.get(&origin).cloned().unwrap_or_default();
                    let runtime =
                        JavaScriptRuntime::new_with_storage_and_session_storage_and_fetcher(
                            &config,
                            storage.local,
                            storage.session,
                            javascript_fetcher(&browser, &session.current().url, &config),
                        )
                        .map_err(|error| error.to_string())?;
                    let completion = runtime
                        .execute_javascript_url(&mut session.current_mut().document, source)
                        .map_err(|error| error.to_string())?;
                    origin_storage.insert(
                        origin,
                        OriginStorage {
                            local: runtime.storage_snapshot(),
                            session: runtime.session_storage_snapshot(),
                        },
                    );
                    if let Some(source) = completion {
                        session.replace_current_document(&source);
                    }
                    false
                } else {
                    session
                        .follow_link(index)
                        .map_err(|error| error.to_string())?;
                    true
                }
            }
            Navigation::SubmitForm {
                form_index,
                submit_control,
            } => {
                session
                    .submit_form(form_index, submit_control)
                    .map_err(|error| error.to_string())?;
                true
            }
            Navigation::EditFormControl {
                form_index,
                control_index,
                value,
            } => {
                session
                    .set_form_control_value(form_index, control_index, value)
                    .map_err(|error| error.to_string())?;
                false
            }
            Navigation::ActivateFormControl {
                form_index,
                control_index,
            } => {
                session
                    .activate_form_control(form_index, control_index)
                    .map_err(|error| error.to_string())?;
                false
            }
            Navigation::Reload => {
                session.reload().map_err(|error| error.to_string())?;
                true
            }
            Navigation::Back => {
                session
                    .back()
                    .ok_or_else(|| "no previous page".to_owned())?;
                false
            }
            Navigation::Forward => {
                session.forward().ok_or_else(|| "no next page".to_owned())?;
                false
            }
        };
        if prepare_document {
            prepare_page(
                session.current_mut(),
                &browser,
                &config,
                &mut origin_storage,
            )
            .map_err(|error| error.to_string())?;
        }
        browser
            .persist_cookies()
            .map_err(|error| error.to_string())?;

        Ok(session.current().document.clone())
    });

    Ok(())
}

fn javascript_url_source(href: &str) -> Option<&str> {
    let (scheme, source) = href.split_once(':')?;
    scheme.eq_ignore_ascii_case("javascript").then_some(source)
}

fn prepare_page(
    page: &mut Page,
    browser: &Browser,
    config: &RuntimeConfig,
    origin_storage: &mut HashMap<String, OriginStorage>,
) -> Result<(), Box<dyn std::error::Error>> {
    if !config.javascript_enabled {
        return Ok(());
    }

    let origin = origin_key(&page.url);
    let storage = origin_storage.get(&origin).cloned().unwrap_or_default();
    let runtime = JavaScriptRuntime::new_with_storage_and_session_storage_and_fetcher(
        config,
        storage.local,
        storage.session,
        javascript_fetcher(browser, &page.url, config),
    )?;
    let mut scripts = Vec::new();
    let mut deferred_scripts = Vec::new();
    for script in &page.document.scripts {
        match script {
            lynx_core::Script::Inline(source) => scripts.push(source.clone()),
            lynx_core::Script::External { source, deferred } => {
                let url = page.url.join(source)?;
                if matches!(url.scheme(), "http" | "https") && !config.javascript_network_enabled {
                    return Err(std::io::Error::other(format!(
                        "blocked network script: {url} (enable with --javascript-network)"
                    ))
                    .into());
                }
                if matches!(url.scheme(), "http" | "https") && url.origin() != page.url.origin() {
                    return Err(std::io::Error::other(format!(
                        "blocked cross-origin script: {url}"
                    ))
                    .into());
                }
                let source = browser.load_source(&page.url, source)?;
                if *deferred {
                    deferred_scripts.push(source);
                } else {
                    scripts.push(source);
                }
            }
        }
    }
    scripts.extend(deferred_scripts);
    runtime.execute_document_scripts(&mut page.document, scripts.iter().map(String::as_str))?;
    origin_storage.insert(
        origin,
        OriginStorage {
            local: runtime.storage_snapshot(),
            session: runtime.session_storage_snapshot(),
        },
    );

    Ok(())
}

#[derive(Debug, Clone, Default)]
struct OriginStorage {
    local: HashMap<String, String>,
    session: HashMap<String, String>,
}

fn origin_key(url: &Url) -> String {
    url.origin().ascii_serialization()
}

fn javascript_fetcher(
    browser: &Browser,
    base: &Url,
    config: &RuntimeConfig,
) -> Option<JavaScriptFetcher> {
    if !config.javascript_network_enabled {
        return None;
    }

    let browser = browser.clone();
    let base = base.clone();
    Some(Arc::new(move |request: &JavaScriptFetchRequest| {
        let url = base
            .join(&request.url)
            .map_err(|error| format!("invalid fetch URL {}: {error}", request.url))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(format!("blocked fetch scheme: {}", url.scheme()));
        }
        if url.origin() != base.origin() {
            return Err(format!("blocked cross-origin fetch: {url}"));
        }
        let response = browser
            .load_source_response_with_request(
                &base,
                url.as_str(),
                &request.method,
                request.body.as_deref(),
                &request.headers,
            )
            .map_err(|error| error.to_string())?;
        if response.url.origin() != base.origin() {
            return Err(format!(
                "blocked cross-origin fetch redirect: {}",
                response.url
            ));
        }
        Ok(JavaScriptFetchResponse {
            url: response.url.to_string(),
            status: response.status,
            headers: response.headers,
            text: response.source,
        })
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;

    use super::{javascript_url_source, prepare_page};
    use lynx_browser::{Browser, Page};
    use lynx_core::{Document, RuntimeConfig, Script};
    use lynx_js::JavaScriptFetchRequest;
    use url::Url;

    #[test]
    fn recognizes_javascript_urls_case_insensitively() {
        assert_eq!(
            javascript_url_source("JavaScript:document.title = 'After'"),
            Some("document.title = 'After'")
        );
        assert_eq!(javascript_url_source("https://example.test"), None);
    }

    #[test]
    fn blocks_network_scripts_without_explicit_permission() {
        let mut page = Page {
            url: Url::parse("https://example.test/index.html").unwrap(),
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![Script::External {
                    source: "script.js".to_owned(),
                    deferred: false,
                }],
            },
        };
        let config = RuntimeConfig {
            javascript_enabled: true,
            ..RuntimeConfig::default()
        };

        let error = prepare_page(
            &mut page,
            &Browser::new().unwrap(),
            &config,
            &mut HashMap::new(),
        )
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("enable with --javascript-network"));
    }

    #[test]
    fn blocks_cross_origin_network_scripts() {
        let mut page = Page {
            url: Url::parse("https://example.test/index.html").unwrap(),
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![Script::External {
                    source: "https://other.test/script.js".to_owned(),
                    deferred: false,
                }],
            },
        };
        let config = RuntimeConfig {
            javascript_enabled: true,
            javascript_network_enabled: true,
            ..RuntimeConfig::default()
        };

        let error = prepare_page(
            &mut page,
            &Browser::new().unwrap(),
            &config,
            &mut HashMap::new(),
        )
        .unwrap_err();

        assert!(error.to_string().contains("blocked cross-origin script"));
    }

    #[test]
    fn isolates_local_storage_by_origin() {
        let browser = Browser::new().unwrap();
        let config = RuntimeConfig {
            javascript_enabled: true,
            ..RuntimeConfig::default()
        };
        let mut storage = HashMap::new();
        let mut first = Page {
            url: Url::parse("https://one.test/index.html").unwrap(),
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![Script::Inline(
                    "localStorage.setItem('token', 'one'); \
                     sessionStorage.setItem('session', 'one');"
                        .to_owned(),
                )],
            },
        };
        prepare_page(&mut first, &browser, &config, &mut storage).unwrap();

        let mut other = Page {
            url: Url::parse("https://two.test/index.html").unwrap(),
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![Script::Inline(
                    "document.body.innerText = String(localStorage.getItem('token')) + ':' + \
                     String(sessionStorage.getItem('session'));"
                        .to_owned(),
                )],
            },
        };
        prepare_page(&mut other, &browser, &config, &mut storage).unwrap();
        assert_eq!(other.document.text, "null:null");

        let mut same_origin = Page {
            url: Url::parse("https://one.test/next.html").unwrap(),
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![Script::Inline(
                    "document.body.innerText = localStorage.getItem('token') + ':' + \
                     sessionStorage.getItem('session');"
                        .to_owned(),
                )],
            },
        };
        prepare_page(&mut same_origin, &browser, &config, &mut storage).unwrap();
        assert_eq!(same_origin.document.text, "one:one");
    }

    #[test]
    fn fetcher_blocks_cross_origin_requests() {
        let browser = Browser::new().unwrap();
        let config = RuntimeConfig {
            javascript_network_enabled: true,
            ..RuntimeConfig::default()
        };
        let fetcher = super::javascript_fetcher(
            &browser,
            &Url::parse("https://example.test/index.html").unwrap(),
            &config,
        )
        .unwrap();

        let error = fetcher(&JavaScriptFetchRequest {
            url: "https://other.test/resource".to_owned(),
            method: "GET".to_owned(),
            headers: HashMap::new(),
            body: None,
        })
        .unwrap_err();

        assert!(error.contains("blocked cross-origin fetch"));
    }

    #[test]
    fn fetcher_blocks_non_http_schemes() {
        let browser = Browser::new().unwrap();
        let config = RuntimeConfig {
            javascript_network_enabled: true,
            ..RuntimeConfig::default()
        };
        let fetcher = super::javascript_fetcher(
            &browser,
            &Url::parse("https://example.test/index.html").unwrap(),
            &config,
        )
        .unwrap();

        let error = fetcher(&JavaScriptFetchRequest {
            url: "file:///etc/passwd".to_owned(),
            method: "GET".to_owned(),
            headers: HashMap::new(),
            body: None,
        })
        .unwrap_err();

        assert!(error.contains("blocked fetch scheme"));
    }

    #[test]
    fn runs_deferred_external_scripts_after_immediate_scripts() {
        let directory =
            std::env::temp_dir().join(format!("lynx-rust-deferred-scripts-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let immediate = directory.join("immediate.js");
        let deferred = directory.join("deferred.js");
        fs::write(&immediate, "document.body.innerText += 'B';").unwrap();
        fs::write(&deferred, "document.body.innerText += 'D';").unwrap();
        let base = Url::from_file_path(directory.join("index.html")).unwrap();
        let mut page = Page {
            url: base,
            document: Document {
                title: String::new(),
                text: String::new(),
                links: Vec::new(),
                forms: Vec::new(),
                scripts: vec![
                    Script::Inline("document.body.innerText += 'A';".to_owned()),
                    Script::External {
                        source: "immediate.js".to_owned(),
                        deferred: false,
                    },
                    Script::Inline("document.body.innerText += 'C';".to_owned()),
                    Script::External {
                        source: "deferred.js".to_owned(),
                        deferred: true,
                    },
                ],
            },
        };
        let config = RuntimeConfig {
            javascript_enabled: true,
            ..RuntimeConfig::default()
        };

        prepare_page(
            &mut page,
            &Browser::new().unwrap(),
            &config,
            &mut HashMap::new(),
        )
        .unwrap();

        assert_eq!(page.document.text, "ABCD");
        fs::remove_file(immediate).unwrap();
        fs::remove_file(deferred).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
