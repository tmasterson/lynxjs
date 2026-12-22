// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub title: String,
    pub text: String,
    pub links: Vec<Link>,
    pub forms: Vec<Form>,
    pub scripts: Vec<Script>,
}

impl Document {
    pub fn empty() -> Self {
        Self {
            title: String::new(),
            text: String::new(),
            links: Vec::new(),
            forms: Vec::new(),
            scripts: Vec::new(),
        }
    }

    pub fn display_lines(&self, width: usize) -> Vec<String> {
        let width = width.max(1);
        let mut lines = Vec::new();

        for paragraph in self.text.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let separator = usize::from(!line.is_empty());
                if line.len() + separator + word.len() > width && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            if !line.is_empty() {
                lines.push(line);
            }
        }

        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub text: String,
    pub href: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    pub action: String,
    pub method: String,
    pub controls: Vec<FormControl>,
}

impl Form {
    pub fn fields(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields_with_submit(None)
    }

    pub fn fields_with_submit(
        &self,
        submit_control: Option<usize>,
    ) -> impl Iterator<Item = (&str, &str)> {
        self.controls
            .iter()
            .enumerate()
            .filter_map(move |(index, control)| {
                (control.successful()
                    || (submit_control == Some(index)
                        && matches!(control.kind, FormControlKind::Submit)
                        && !control.name.is_empty()))
                .then_some((control.name.as_str(), control.value.as_str()))
            })
    }

    pub fn visible_controls(&self) -> impl Iterator<Item = (usize, &FormControl)> {
        self.controls
            .iter()
            .enumerate()
            .filter(|(_, control)| !matches!(control.kind, FormControlKind::Hidden))
    }
}

impl FormControl {
    pub fn successful(&self) -> bool {
        !self.name.is_empty()
            && match self.kind {
                FormControlKind::Checkbox { checked } => checked,
                FormControlKind::Submit => false,
                _ => true,
            }
    }

    pub fn is_editable(&self) -> bool {
        matches!(self.kind, FormControlKind::Text | FormControlKind::TextArea)
    }

    pub fn is_activatable(&self) -> bool {
        matches!(
            self.kind,
            FormControlKind::Checkbox { .. } | FormControlKind::Select { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormControl {
    pub name: String,
    pub value: String,
    pub kind: FormControlKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormControlKind {
    Text,
    Hidden,
    TextArea,
    Select { options: Vec<String> },
    Checkbox { checked: bool },
    Submit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Script {
    Inline(String),
    External { source: String, deferred: bool },
}

#[cfg(test)]
mod tests {
    use super::{Document, Form, FormControl, FormControlKind};

    #[test]
    fn document_text_wraps_at_the_requested_width() {
        let mut document = Document::empty();
        document.text = "one two three".to_owned();

        assert_eq!(document.display_lines(7), ["one two", "three"]);
    }

    #[test]
    fn form_fields_exclude_empty_names_and_unchecked_controls() {
        let form = Form {
            action: String::new(),
            method: "GET".to_owned(),
            controls: vec![
                FormControl {
                    name: "query".to_owned(),
                    value: "lynx".to_owned(),
                    kind: FormControlKind::Text,
                },
                FormControl {
                    name: "disabled".to_owned(),
                    value: "yes".to_owned(),
                    kind: FormControlKind::Checkbox { checked: false },
                },
            ],
        };

        assert_eq!(form.fields().collect::<Vec<_>>(), [("query", "lynx")]);
    }

    #[test]
    fn selected_submit_is_included_in_form_fields() {
        let form = Form {
            action: String::new(),
            method: "GET".to_owned(),
            controls: vec![FormControl {
                name: "action".to_owned(),
                value: "save".to_owned(),
                kind: FormControlKind::Submit,
            }],
        };

        assert_eq!(
            form.fields_with_submit(Some(0)).collect::<Vec<_>>(),
            [("action", "save")]
        );
    }

    #[test]
    fn only_text_like_controls_are_editable() {
        let text = FormControl {
            name: "query".to_owned(),
            value: String::new(),
            kind: FormControlKind::Text,
        };
        let hidden = FormControl {
            name: "token".to_owned(),
            value: String::new(),
            kind: FormControlKind::Hidden,
        };

        assert!(text.is_editable());
        assert!(!hidden.is_editable());
    }
}
