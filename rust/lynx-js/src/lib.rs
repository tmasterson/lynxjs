use lynx_core::{Document, RuntimeConfig};
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub struct JavaScriptRuntime {
    context: Context,
    _runtime: Runtime,
}

impl JavaScriptRuntime {
    pub fn new(config: &RuntimeConfig) -> Result<Self, JavaScriptError> {
        let runtime = Runtime::new().map_err(JavaScriptError::engine)?;
        runtime.set_memory_limit(config.javascript_memory_limit_bytes);
        runtime.set_max_stack_size(config.javascript_memory_limit_bytes / 4);
        let context = Context::full(&runtime).map_err(JavaScriptError::engine)?;

        Ok(Self {
            context,
            _runtime: runtime,
        })
    }

    pub fn execute(&self, source: &str) -> Result<(), JavaScriptError> {
        self.context
            .with(|context| context.eval::<(), _>(source))
            .map_err(JavaScriptError::engine)
    }

    pub fn execute_document_scripts<'a>(
        &self,
        document: &mut Document,
        scripts: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), JavaScriptError> {
        let state = DocumentState {
            title: document.title.clone(),
            text: document.text.clone(),
        };
        let state = serde_json::to_string(&state).map_err(JavaScriptError::engine)?;
        let setup = format!(
            "globalThis.document = {{ title: {state}.title, body: {{ \
             innerText: {state}.text, textContent: {state}.text }} }};"
        );
        self.execute(&setup)?;

        for script in scripts {
            self.execute(script)?;
        }

        let state = self
            .context
            .with(|context| {
                context.eval::<String, _>(
                    "JSON.stringify({\
                     title: String(globalThis.document.title ?? ''),\
                     text: String(globalThis.document.body?.innerText \
                         ?? globalThis.document.body?.textContent ?? '')\
                     })",
                )
            })
            .map_err(JavaScriptError::engine)?;
        let state =
            serde_json::from_str::<DocumentState>(&state).map_err(JavaScriptError::engine)?;
        document.title = state.title;
        document.text = state.text;

        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct DocumentState {
    title: String,
    text: String,
}

#[derive(Debug, Error)]
pub enum JavaScriptError {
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
    use lynx_core::RuntimeConfig;

    use super::JavaScriptRuntime;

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
}
