use std::process::ExitCode;

use clap::Parser;
use lynx_browser::{Browser, BrowserSession, Page};
use lynx_core::RuntimeConfig;
use lynx_js::JavaScriptRuntime;
use lynx_terminal::Navigation;

#[derive(Debug, Parser)]
#[command(about = "Rust implementation of the Lynx terminal browser")]
struct Arguments {
    #[arg(value_name = "URL_OR_PATH")]
    address: String,
    #[arg(long, help = "Enable JavaScript for this session")]
    javascript: bool,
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
    let config = RuntimeConfig {
        javascript_enabled: arguments.javascript,
        ..RuntimeConfig::default()
    };

    let browser = Browser::new()?;
    let mut session = BrowserSession::open(browser.clone(), &arguments.address)?;
    prepare_page(session.current_mut(), &browser, &config)?;

    if arguments.dump {
        println!("{}", session.current().document.text);
        return Ok(());
    }

    lynx_terminal::show(session.current().document.clone(), move |navigation| {
        match navigation {
            Navigation::FollowLink(index) => {
                session
                    .follow_link(index)
                    .map_err(|error| error.to_string())?;
            }
            Navigation::Back => {
                session
                    .back()
                    .ok_or_else(|| "no previous page".to_owned())?;
            }
        }
        prepare_page(session.current_mut(), &browser, &config)
            .map_err(|error| error.to_string())?;

        Ok(session.current().document.clone())
    });

    Ok(())
}

fn prepare_page(
    page: &mut Page,
    browser: &Browser,
    config: &RuntimeConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    if !config.javascript_enabled {
        return Ok(());
    }

    let runtime = JavaScriptRuntime::new(config)?;
    let scripts = page.document.scripts.iter().map(|script| match script {
        lynx_core::Script::Inline(source) => Ok(source.clone()),
        lynx_core::Script::External(source) => browser.load_source(&page.url, source),
    });
    let scripts = scripts.collect::<Result<Vec<_>, _>>()?;
    runtime.execute_document_scripts(&mut page.document, scripts.iter().map(String::as_str))?;

    Ok(())
}
