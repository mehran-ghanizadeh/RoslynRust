//! Reusable Dropdown (ComboBox) component for GPUI dialogs.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownId {
    Theme,
    EditorFont,
    UiFont,
    PaneDock,
    TabSize,
}

#[derive(Debug, Clone)]
pub struct DropdownItem {
    pub value: String,
    pub label: String,
    /// Optional font family used to preview the label (font pickers).
    pub preview_font: Option<String>,
}

impl DropdownItem {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            preview_font: None,
        }
    }

    pub fn with_font(mut self, font: impl Into<String>) -> Self {
        self.preview_font = Some(font.into());
        self
    }
}

pub fn find_label(items: &[DropdownItem], value: &str) -> String {
    items
        .iter()
        .find(|i| i.value == value)
        .map(|i| i.label.clone())
        .unwrap_or_else(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropdown_label_lookup_falls_back_to_value() {
        let items = vec![
            DropdownItem::new("4", "4 spaces"),
            DropdownItem::new("right", "Right side"),
        ];
        assert_eq!(find_label(&items, "4"), "4 spaces");
        assert_eq!(find_label(&items, "bottom"), "bottom");
    }
}
