//! Lists of values, as written on the command line: `[BLUE, "bleu foncé"]`
//!
//! The syntax is the one of the lists of the Doka Filter Syntax (DFS), except that these lists
//! hold values and not patterns: an unescaped `%` is an error. See F0010.

use std::fmt;

/// A syntax error in a list, with the place of the faulty character
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListError {
    /// The text that was read
    pub(crate) text: String,
    /// Index of the faulty character in the text, from 0
    pub(crate) index: usize,
    pub(crate) message: &'static str,
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ListError {}

const LIST_EXPECTED: &str = "A list of values in brackets was expected";
const MISSING_BRACKET: &str = "Missing closing bracket";
pub(crate) const MISSING_QUOTE: &str = "Missing closing quote";
const INVALID_ELEMENT: &str = "Invalid element in the list";
const TEXT_AFTER_LIST: &str = "Unexpected text after the list";
const INVALID_ESCAPE: &str = "Invalid escape sequence in string literal";
const WILDCARD: &str = "Wildcard not allowed in a value. Write \"#%\" between quotes";

/// Characters allowed in an element without quotes
fn is_bare_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

struct ListReader {
    chars: Vec<char>,
    index: usize,
}

impl ListReader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn skip_spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.index += 1;
        }
    }

    fn error(&self, index: usize, message: &'static str) -> ListError {
        ListError { text: self.chars.iter().collect(), index, message }
    }

    /// The current character cannot be there
    fn unexpected(&self) -> ListError {
        let message = match self.peek() {
            None => MISSING_BRACKET,
            Some('%') => WILDCARD,
            Some(_) => INVALID_ELEMENT,
        };
        self.error(self.index, message)
    }

    fn read_list(&mut self) -> Result<Vec<String>, ListError> {
        self.skip_spaces();
        if self.peek() != Some('[') {
            return Err(self.error(self.index, LIST_EXPECTED));
        }
        self.index += 1;
        self.skip_spaces();

        let mut values = vec![];
        if self.peek() == Some(']') {
            self.index += 1;
        } else {
            loop {
                self.skip_spaces();
                values.push(self.read_element()?);
                self.skip_spaces();
                match self.peek() {
                    Some(',') => self.index += 1,
                    Some(']') => {
                        self.index += 1;
                        break;
                    }
                    _ => return Err(self.unexpected()),
                }
            }
        }

        self.skip_spaces();
        if self.peek().is_some() {
            return Err(self.error(self.index, TEXT_AFTER_LIST));
        }
        Ok(values)
    }

    fn read_element(&mut self) -> Result<String, ListError> {
        if self.peek() == Some('"') {
            return self.read_quoted();
        }
        let start = self.index;
        while self.peek().is_some_and(is_bare_char) {
            self.index += 1;
        }
        if self.index == start {
            return Err(self.unexpected());
        }
        Ok(self.chars[start..self.index].iter().collect())
    }

    /// The index is on the opening quote. At the end, it is after the closing one.
    fn read_quoted(&mut self) -> Result<String, ListError> {
        let opening = self.index;
        let mut value = String::new();
        self.index += 1;
        while let Some(c) = self.peek() {
            match c {
                '"' => {
                    self.index += 1;
                    return Ok(value);
                }
                '%' => return Err(self.error(self.index, WILDCARD)),
                '#' => match self.chars.get(self.index + 1) {
                    Some(&escaped @ ('"' | '%' | '#')) => {
                        value.push(escaped);
                        self.index += 2;
                    }
                    Some(_) => return Err(self.error(self.index, INVALID_ESCAPE)),
                    None => break,
                },
                _ => {
                    value.push(c);
                    self.index += 1;
                }
            }
        }
        Err(self.error(opening, MISSING_QUOTE))
    }
}

/// Read a list. The order and the duplicates are kept.
pub(crate) fn parse_list(text: &str) -> Result<Vec<String>, ListError> {
    ListReader { chars: text.chars().collect(), index: 0 }.read_list()
}

/// Write the values as a list that `parse_list` and a DFS filter can read
pub(crate) fn format_list(values: &[String]) -> String {
    let elements: Vec<String> = values
        .iter()
        .map(|value| {
            if !value.is_empty() && value.chars().all(is_bare_char) {
                value.clone()
            } else {
                format!("\"{}\"", value.replace('#', "##").replace('"', "#\"").replace('%', "#%"))
            }
        })
        .collect();
    format!("[{}]", elements.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_error(text: &str, index: usize, message: &str) {
        let error = parse_list(text).expect_err(text);
        assert_eq!((index, message), (error.index, error.message), "list=[{}]", text);
    }

    #[test]
    fn ut_f0010_read_valid_lists() {
        let cases: &[(&str, &[&str])] = &[
            ("[BLUE, RED]", &["BLUE", "RED"]),
            ("  [ BLUE ,RED ]  ", &["BLUE", "RED"]),
            (r#"["bleu foncé", RED]"#, &["bleu foncé", "RED"]),
            (r#"["rouge, vif", "(brun)", "[vert]"]"#, &["rouge, vif", "(brun)", "[vert]"]),
            (r###"["50#%", "n##1", "dit #"or#""]"###, &["50%", "n#1", "dit \"or\""]),
            (r#"[" a "]"#, &[" a "]),
            ("[RED, BLUE, RED]", &["RED", "BLUE", "RED"]),
            ("[IN_PROGRESS, A-1]", &["IN_PROGRESS", "A-1"]),
            ("[]", &[]),
            ("[ ]", &[]),
        ];
        for (text, expected) in cases {
            assert_eq!(*expected, parse_list(text).expect(text).as_slice(), "list=[{}]", text);
        }
    }

    #[test]
    fn ut_f0010_refuse_wrong_lists() {
        assert_error("BLUE", 0, LIST_EXPECTED);
        assert_error("", 0, LIST_EXPECTED);
        assert_error("[BLUE", 5, MISSING_BRACKET);
        assert_error("[", 1, MISSING_BRACKET);
        assert_error(r#"["BLUE]"#, 1, MISSING_QUOTE);
        assert_error(r#"["BLUE#"#, 1, MISSING_QUOTE);
        assert_error("[BLUE, RED,]", 11, INVALID_ELEMENT);
        assert_error("[BLUE,,RED]", 6, INVALID_ELEMENT);
        assert_error("[bleu foncé]", 6, INVALID_ELEMENT);
        assert_error("[foncé]", 5, INVALID_ELEMENT);
        assert_error("[BLUE] RED", 7, TEXT_AFTER_LIST);
        assert_error(r#"["n#1"]"#, 3, INVALID_ESCAPE);
        assert_error("[G%]", 2, WILDCARD);
        assert_error(r#"["50%"]"#, 4, WILDCARD);
    }

    #[test]
    fn ut_f0010_written_list_can_be_read_back() {
        let values: Vec<String> = ["BLUE", "bleu foncé", "50%", "n#1", "a\"b", "#%", "a, b", "(x)", "[y]", "", " "]
            .iter()
            .map(|v| v.to_string())
            .collect();
        assert_eq!(values, parse_list(&format_list(&values)).unwrap());
    }

    #[test]
    fn ut_f0010_quote_only_when_needed() {
        let values: Vec<String> = ["bleu foncé", "50%", "RED"].iter().map(|v| v.to_string()).collect();
        assert_eq!(r##"["bleu foncé", "50#%", RED]"##, format_list(&values));
        assert_eq!("[]", format_list(&[]));
    }
}
