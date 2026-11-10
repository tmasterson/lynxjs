use lynx_core::Document;
use pancurses::{curs_set, endwin, initscr, noecho, Input, Window};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Navigation {
    FollowLink(usize),
    SubmitForm(usize),
    EditFormControl {
        form_index: usize,
        control_index: usize,
        value: String,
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
    let mut status = String::new();
    render(&window, &document, selected_link, &status);

    loop {
        match window.getch() {
            Some(Input::Character('q')) | Some(Input::KeyExit) => break,
            Some(Input::KeyResize) => render(&window, &document, selected_link, &status),
            Some(Input::KeyUp) => {
                selected_link = selected_link.saturating_sub(1);
                render(&window, &document, selected_link, &status);
            }
            Some(Input::KeyDown) => {
                selected_link = selected_link
                    .saturating_add(1)
                    .min(document.links.len().saturating_sub(1));
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('\n')) => {
                if document.links.is_empty() {
                    continue;
                }
                match navigate(Navigation::FollowLink(selected_link)) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('b')) => {
                match navigate(Navigation::Back) {
                    Ok(previous) => {
                        document = previous;
                        selected_link = 0;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('f')) => {
                match navigate(Navigation::Forward) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('s')) => {
                if document.forms.is_empty() {
                    status = "no form to submit".to_owned();
                } else {
                    match navigate(Navigation::SubmitForm(0)) {
                        Ok(next) => {
                            document = next;
                            selected_link = 0;
                            status.clear();
                        }
                        Err(error) => status = error,
                    }
                }
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('e')) => {
                if let Some((form_index, control_index, name, value)) =
                    first_editable_control(&document)
                {
                    if let Some(value) = prompt_for_value(&window, &name, &value) {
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
                    status = "no editable form control".to_owned();
                }
                render(&window, &document, selected_link, &status);
            }
            Some(Input::Character('r')) => {
                match navigate(Navigation::Reload) {
                    Ok(next) => {
                        document = next;
                        selected_link = 0;
                        status.clear();
                    }
                    Err(error) => status = error,
                }
                render(&window, &document, selected_link, &status);
            }
            _ => {}
        }
    }

    endwin();
}

fn render(window: &Window, document: &Document, selected_link: usize, status: &str) {
    let (_, width) = window.get_max_yx();
    window.clear();
    window.mvaddstr(0, 0, &document.title);
    window.mvaddstr(
        1,
        0,
        "Up/Down: select  Enter: follow  e: edit form  s: submit form  r: reload  b: back  f: forward  q: quit",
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
    for (index, form) in document.forms.iter().enumerate() {
        let fields = form
            .fields()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(" ");
        window.mvaddstr(
            (form_start + index) as i32,
            0,
            format!("[form {} {}] {fields}", index + 1, form.method),
        );
    }
    if !status.is_empty() {
        window.mvaddstr((form_start + document.forms.len() + 1) as i32, 0, status);
    }

    window.refresh();
}

fn first_editable_control(document: &Document) -> Option<(usize, usize, String, String)> {
    document
        .forms
        .iter()
        .enumerate()
        .find_map(|(form_index, form)| {
            form.controls
                .iter()
                .enumerate()
                .find(|(_, control)| control.is_editable())
                .map(|(control_index, control)| {
                    (
                        form_index,
                        control_index,
                        control.name.clone(),
                        control.value.clone(),
                    )
                })
        })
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
