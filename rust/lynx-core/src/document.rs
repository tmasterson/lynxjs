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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Script {
    Inline(String),
    External(String),
}

#[cfg(test)]
mod tests {
    use super::Document;

    #[test]
    fn document_text_wraps_at_the_requested_width() {
        let mut document = Document::empty();
        document.text = "one two three".to_owned();

        assert_eq!(document.display_lines(7), ["one two", "three"]);
    }
}
