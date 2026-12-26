use crate::protocol::NuGetSearchItem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveModal {
    GoToLine,
    NuGetBrowser,
    Imports,
    Options,
    About,
    ConfirmClose,
    ScriptInput,
}

#[derive(Debug, Clone, Default)]
pub struct NuGetModalState {
    pub query: String,
    pub loading: bool,
    pub results: Vec<NuGetSearchItem>,
    pub selected_idx: Option<usize>,
    pub versions: Vec<String>,
    pub selected_version: String,
    pub show_readme: bool,
    pub readme_markdown: Option<String>,
}

impl NuGetModalState {
    pub fn selected_item(&self) -> Option<&NuGetSearchItem> {
        self.selected_idx.and_then(|i| self.results.get(i))
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImportsModalState {
    pub custom_input: String,
    /// Filter namespaces text.
    pub filter: String,
    pub known_namespaces: Vec<String>,
}

impl ImportsModalState {
    pub fn new(current: &[String]) -> Self {
        let mut known = vec![
            "System".to_string(),
            "System.Collections.Generic".into(),
            "System.IO".into(),
            "System.Linq".into(),
            "System.Net.Http".into(),
            "System.Text".into(),
            "System.Text.Json".into(),
            "System.Text.RegularExpressions".into(),
            "System.Threading".into(),
            "System.Threading.Tasks".into(),
            "System.Xml.Linq".into(),
            "Microsoft.Data.Sqlite".into(),
            "Microsoft.EntityFrameworkCore".into(),
        ];
        for ns in current {
            if !known.iter().any(|k| k == ns) {
                known.push(ns.clone());
            }
        }
        Self {
            custom_input: String::new(),
            filter: String::new(),
            known_namespaces: known,
        }
    }
}
