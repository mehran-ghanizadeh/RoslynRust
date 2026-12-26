use regex::{Regex, RegexBuilder};

#[derive(Debug, Clone, Default)]
pub struct FindState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub matches: Vec<(usize, usize)>,
    pub active_match: usize,
    pub regex_error: Option<String>,
}

impl FindState {
    pub fn build_regex(&self) -> Result<Option<Regex>, String> {
        if self.query.is_empty() {
            return Ok(None);
        }
        let mut pattern = if self.use_regex {
            self.query.clone()
        } else {
            regex::escape(&self.query)
        };
        if self.whole_word {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .build()
            .map(Some)
            .map_err(|e| e.to_string())
    }

    pub fn recompute(&mut self, text: &str) {
        self.matches.clear();
        self.regex_error = None;
        match self.build_regex() {
            Ok(Some(re)) => {
                for m in re.find_iter(text) {
                    self.matches.push((m.start(), m.end()));
                }
                if self.active_match >= self.matches.len() {
                    self.active_match = 0;
                }
            }
            Ok(None) => {
                self.active_match = 0;
            }
            Err(err) => {
                self.regex_error = Some(err);
                self.active_match = 0;
            }
        }
    }

    pub fn next_match(&mut self) -> Option<(usize, usize)> {
        if self.matches.is_empty() {
            return None;
        }
        self.active_match = (self.active_match + 1) % self.matches.len();
        Some(self.matches[self.active_match])
    }

    pub fn prev_match(&mut self) -> Option<(usize, usize)> {
        if self.matches.is_empty() {
            return None;
        }
        self.active_match = if self.active_match == 0 {
            self.matches.len() - 1
        } else {
            self.active_match - 1
        };
        Some(self.matches[self.active_match])
    }

    pub fn current_match(&self) -> Option<(usize, usize)> {
        self.matches.get(self.active_match).copied()
    }

    pub fn replace_current(&mut self, text: &mut String) -> bool {
        self.recompute(text);
        let Some((a, b)) = self.current_match() else {
            return false;
        };
        text.replace_range(a..b, &self.replace);
        self.recompute(text);
        true
    }

    pub fn replace_all(&mut self, text: &mut String) -> usize {
        let Ok(Some(re)) = self.build_regex() else {
            return 0;
        };
        let count = re.find_iter(text).count();
        if count > 0 {
            let replaced = re.replace_all(text, self.replace.as_str()).into_owned();
            *text = replaced;
        }
        self.recompute(text);
        count
    }

    pub fn status_label(&self) -> String {
        if self.regex_error.is_some() {
            "Invalid regex".into()
        } else if self.query.is_empty() {
            "0 / 0".into()
        } else if self.matches.is_empty() {
            "No results".into()
        } else {
            format!("{} / {}", self.active_match + 1, self.matches.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_and_replace_case_whole_word_and_regex() {
        let mut text = "var foo = 1; var Foo = 2; var foobar = 3;".to_string();
        let mut f = FindState::default();
        f.query = "foo".into();
        f.recompute(&text);
        assert_eq!(f.matches.len(), 3);

        f.whole_word = true;
        f.recompute(&text);
        assert_eq!(f.matches.len(), 2);

        f.match_case = true;
        f.recompute(&text);
        assert_eq!(f.matches.len(), 1);

        f.replace = "baz".into();
        assert!(f.replace_current(&mut text));
        assert!(text.contains("var baz = 1;"));

        let mut f2 = FindState::default();
        f2.query = r"\d+".into();
        f2.use_regex = true;
        f2.replace = "99".into();
        let replaced = f2.replace_all(&mut text);
        assert_eq!(replaced, 3);
        assert_eq!(text, "var baz = 99; var Foo = 99; var foobar = 99;");
    }
}
