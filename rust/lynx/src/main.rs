use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{ArgAction, Parser};
use lynx_browser::{Browser, BrowserSession, Page};
use lynx_core::RuntimeConfig;
use lynx_js::JavaScriptRuntime;
use lynx_terminal::Navigation;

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
    #[arg(long, value_name = "PATH", help = "Read site configuration from PATH")]
    config: Option<PathBuf>,
    #[arg(long, value_name = "PATH", help = "Read user configuration from PATH")]
    user_config: Option<PathBuf>,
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

    let browser = Browser::new()?;
    let mut session = BrowserSession::open(browser.clone(), &arguments.address)?;
    prepare_page(session.current_mut(), &browser, &config)?;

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
        if arguments.javascript {
            config.javascript_enabled = true;
        }
        if arguments.no_javascript {
            config.javascript_enabled = false;
        }

        Ok(config)
    }

    lynx_terminal::show(session.current().document.clone(), move |navigation| {
        match navigation {
            Navigation::FollowLink(index) => {
                session
                    .follow_link(index)
                    .map_err(|error| error.to_string())?;
            }
            Navigation::SubmitForm(index) => {
                session
                    .submit_form(index)
                    .map_err(|error| error.to_string())?;
            }
            Navigation::EditFormControl {
                form_index,
                control_index,
                value,
            } => {
                session
                    .set_form_control_value(form_index, control_index, value)
                    .map_err(|error| error.to_string())?;
            }
            Navigation::Reload => {
                session.reload().map_err(|error| error.to_string())?;
            }
            Navigation::Back => {
                session
                    .back()
                    .ok_or_else(|| "no previous page".to_owned())?;
            }
            Navigation::Forward => {
                session.forward().ok_or_else(|| "no next page".to_owned())?;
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
