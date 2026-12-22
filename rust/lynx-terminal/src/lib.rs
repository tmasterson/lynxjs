// Copyright 1997-2013, 2014 Thomas E. Dickey
// Copyright (C) 1995 University of Kansas.
//
// This file is part of Lynx, a text-based WWW browser.
// Lynx is free software, distributed under the GNU General Public License,
// version 2. See the repository's COPYING and COPYHEADER files.
// SPDX-License-Identifier: GPL-2.0-only

use lynx_core::{Document, FormControl, FormControlKind};
use pancurses::{curs_set, endwin, initscr, noecho, Input, Window};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Navigation {
    FollowLink(usize),
    SubmitForm {
        form_index: usize,
        submit_control: Option<usize>,
    },
    EditFormControl {
        form_index: usize,
        control_index: usize,
        value: String,
    },
    ActivateFormControl {
        form_index: usize,
        control_index: usize,
    },
    Back,
    Forward,
    Reload,
}

pub fn show<F>(document: Document, mut navigate: F)
where
    F: FnMut(Navigation) -> Result<Document, String>,
{
    let window = initscr();
    noecho();
    curs_set(0);
    window.keypad(true);
    let mut document = document;
    let mut selected_link = 0;
    let mut selected_form_control = None;
    let mut status = String::new();
    render(
        &window,
        &document,
        selected_link,
        selected_form_control,
        &status,
    );

    loop {
        match window.getch() {
            Some(Input::Character('q')) | Some(Input::KeyExit) => break,
            Some(Input::KeyResize) => render(
                &window,
                &document,
                selected_link,
                selected_form_control,
                &status,
            ),
            Some(Input::KeyUp) => {
                selected_link = selected_link.saturating_sub(1);
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::KeyDown) => {
                selected_link = selected_link
                    .saturating_add(1)
                    .min(document.links.len().saturating_sub(1));
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(key @ (Input::Character('[') | Input::Character(']'))) => {
                let forward = matches!(key, Input::Character(']'));
                selected_form_control =
                    advance_form_control(&document, selected_form_control, forward);
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::KeyRight | Input::KeyEnter | Input::Character('\n')) => {
                let navigation = selected_form_control
                    .map(|(form_index, control_index)| {
                        let control = &document.forms[form_index].controls[control_index];
                        if matches!(control.kind, FormControlKind::Submit) {
                            Navigation::SubmitForm {
                                form_index,
                                submit_control: Some(control_index),
                            }
                        } else {
                            Navigation::ActivateFormControl {
                                form_index,
                                control_index,
                            }
                        }
                    })
                    .or_else(|| {
                        (!document.links.is_empty())
                            .then_some(Navigation::FollowLink(selected_link))
                    });
                let Some(navigation) = navigation else {
                    continue;
                };
                match navigate(navigation) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        selected_form_control = None;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::KeyLeft | Input::Character('u')) => {
                match navigate(Navigation::Back) {
                    Ok(previous) => {
                        document = previous;
                        selected_link = 0;
                        selected_form_control = None;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::Character('\x16')) => {
                match navigate(Navigation::Forward) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        selected_form_control = None;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::Character('e')) => {
                if let Some((form_index, control_index)) = selected_form_control {
                    let control = &document.forms[form_index].controls[control_index];
                    if !control.is_editable() {
                        status = "selected control is not editable".to_owned();
                    } else if let Some(value) =
                        prompt_for_value(&window, &control.name, &control.value)
                    {
                        match navigate(Navigation::EditFormControl {
                            form_index,
                            control_index,
                            value,
                        }) {
                            Ok(next) => {
                                document = next;
                                status.clear();
                            }
                            Err(error) => status = error,
                        }
                    }
                } else {
                    status = "no form control selected".to_owned();
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::Character(' ')) => {
                if let Some((form_index, control_index)) = selected_form_control {
                    match navigate(Navigation::ActivateFormControl {
                        form_index,
                        control_index,
                    }) {
                        Ok(next) => {
                            document = next;
                            status.clear();
                        }
                        Err(error) => status = error,
                    }
                } else {
                    status = "no form control selected".to_owned();
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            Some(Input::Character('\x13')) => {
                match navigate(Navigation::Reload) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        selected_form_control = None;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(
                    &window,
                    &document,
                    selected_link,
                    selected_form_control,
                    &status,
                );
            }
            _ => {}
        }
    }

    endwin();
}

fn render(
    window: &Window,
    document: &Document,
    selected_link: usize,
    selected_form_control: Option<(usize, usize)>,
    status: &str,
) {
    let (_, width) = window.get_max_yx();
    window.clear();
    window.mvaddstr(0, 0, &document.title);
    window.mvaddstr(
        1,
        0,
        "Up/Down: link  Left/Right: back/activate  u: back  Ctrl-V: forward  Ctrl-S: reload  [/]: form field  Space: toggle/select  e: edit  q: quit",
    );

    let text_lines = document
        .display_lines((width - 1).max(1) as usize)
        .into_iter()
        .enumerate();
    for (index, line) in text_lines {
        window.mvaddstr((index + 3) as i32, 0, line);
    }
    let link_start = document.display_lines((width - 1).max(1) as usize).len() + 4;
    for (index, link) in document.links.iter().enumerate() {
        let marker = if index == selected_link { ">" } else { " " };
        let label = if link.text.is_empty() {
            &link.href
        } else {
            &link.text
        };
        window.mvaddstr(
            (link_start + index) as i32,
            0,
            format!("{marker} [{}] {label}", index + 1),
        );
    }
    let form_start = link_start + document.links.len() + usize::from(!document.links.is_empty());
    let mut form_line = form_start;
    for (form_index, form) in document.forms.iter().enumerate() {
        window.mvaddstr(
            form_line as i32,
            0,
            format!("[form {} {}]", form_index + 1, form.method),
        );
        form_line += 1;
        for (control_index, control) in form.visible_controls() {
            let marker = if selected_form_control == Some((form_index, control_index)) {
                ">"
            } else {
                " "
            };
            window.mvaddstr(
                form_line as i32,
                0,
                format!("{marker} {}", control_label(control)),
            );
            form_line += 1;
        }
    }
    if !status.is_empty() {
        window.mvaddstr((form_line + 1) as i32, 0, status);
    }

    window.refresh();
}

fn advance_form_control(
    document: &Document,
    selected: Option<(usize, usize)>,
    forward: bool,
) -> Option<(usize, usize)> {
    let controls = document
        .forms
        .iter()
        .enumerate()
        .flat_map(|(form_index, form)| {
            form.visible_controls()
                .map(move |(control_index, _)| (form_index, control_index))
        })
        .collect::<Vec<_>>();
    if controls.is_empty() {
        return None;
    }
    if selected.is_none() {
        return controls.first().copied();
    }

    let index = selected
        .and_then(|current| controls.iter().position(|&control| control == current))
        .unwrap_or(0);
    let next = if forward {
        (index + 1) % controls.len()
    } else {
        (index + controls.len() - 1) % controls.len()
    };
    controls.get(next).copied()
}

fn control_label(control: &FormControl) -> String {
    match &control.kind {
        FormControlKind::Checkbox { checked } => {
            format!("[{}] {}", if *checked { "x" } else { " " }, control.name)
        }
        FormControlKind::Select { .. } => format!("{}: {}", control.name, control.value),
        FormControlKind::Submit => format!("[submit] {}", control.value),
        _ => format!("{}: {}", control.name, control.value),
    }
}

fn prompt_for_value(window: &Window, name: &str, initial: &str) -> Option<String> {
    let (height, _) = window.get_max_yx();
    let mut value = initial.to_owned();

    loop {
        window.mvaddstr(
            height - 1,
            0,
            format!("{name}: {value}  (Enter saves, Ctrl-U clears, Esc cancels)"),
        );
        window.refresh();
        match window.getch() {
            Some(Input::Character('\n')) => return Some(value),
            Some(Input::Character('\x1b')) => return None,
            Some(Input::Character('\x08' | '\x7f')) => {
                value.pop();
            }
            Some(Input::Character('\x15')) => value.clear(),
            Some(Input::Character(character)) if !character.is_control() => value.push(character),
            _ => {}
        }
    }
}
