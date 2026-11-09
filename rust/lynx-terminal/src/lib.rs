use lynx_core::Document;
use pancurses::{curs_set, endwin, initscr, noecho, Input, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    FollowLink(usize),
    Back,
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
            _ => {}
        }
    }

    endwin();
}

fn render(window: &Window, document: &Document, selected_link: usize, status: &str) {
    let (_, width) = window.get_max_yx();
    window.clear();
    window.mvaddstr(0, 0, &document.title);
    window.mvaddstr(1, 0, "Up/Down: select  Enter: follow  b: back  q: quit");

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
    if !status.is_empty() {
        window.mvaddstr((link_start + document.links.len() + 1) as i32, 0, status);
    }

    window.refresh();
}
