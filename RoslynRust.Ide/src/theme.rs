use crate::syntax::TokenKind;
use gpui::{rgb, Rgba};

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    #[allow(dead_code)]
    pub is_dark: bool,
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface_alt: Rgba,
    pub editor_bg: Rgba,
    pub gutter_bg: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub selection: Rgba,
    pub current_line: Rgba,
    pub paused_line: Rgba,
    pub status_bg: Rgba,
    pub status_fg: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub error: Rgba,
    pub error_bg: Rgba,
    // Toolbar icon palette (adapted for dark vs light chrome)
    pub icon_blue: Rgba,
    pub icon_gold: Rgba,
    pub icon_green: Rgba,
    pub icon_teal: Rgba,
    pub icon_red: Rgba,
    pub icon_purple: Rgba,
    pub icon_lblue: Rgba,
    pub icon_yellow: Rgba,
    // Syntax colors
    pub syn_keyword: Rgba,
    pub syn_control: Rgba,
    pub syn_type: Rgba,
    pub syn_string: Rgba,
    pub syn_comment: Rgba,
    pub syn_number: Rgba,
    pub syn_directive: Rgba,
    pub syn_operator: Rgba,
}

impl Theme {
    pub const ALL_NAMES: &'static [&'static str] = &[
        "VS Dark+",
        "Monokai",
        "One Dark Pro",
        "Dracula",
        "Blazer",
        "QB64 Super Dark Blue",
        "Nord",
        "Ubuntu",
        "VS Blue",
        "VS Light",
    ];

    pub fn by_name(name: &str) -> Self {
        match name {
            "Monokai" => Self::monokai(),
            "One Dark Pro" => Self::one_dark_pro(),
            "Dracula" => Self::dracula(),
            "Blazer" => Self::blazer(),
            "QB64 Super Dark Blue" => Self::qb64_super_dark_blue(),
            "Nord" => Self::nord(),
            "Ubuntu" => Self::ubuntu(),
            "VS Blue" => Self::vs_blue(),
            "VS Light" => Self::vs_light(),
            _ => Self::vs_dark_plus(),
        }
    }

    pub fn vs_dark_plus() -> Self {
        Self {
            name: "VS Dark+",
            is_dark: true,
            bg: rgb(0x181818),
            surface: rgb(0x1f1f1f),
            surface_alt: rgb(0x282828),
            editor_bg: rgb(0x1e1e1e),
            gutter_bg: rgb(0x1b1b1b),
            border: rgb(0x333333),
            text: rgb(0xd4d4d4),
            text_muted: rgb(0x8c8c8c),
            accent: rgb(0x007acc),
            accent_soft: rgb(0x1f3a52),
            selection: rgb(0x264f78),
            current_line: rgb(0x262626),
            paused_line: rgb(0x4c3f14),
            status_bg: rgb(0x007acc),
            status_fg: rgb(0xffffff),
            success: rgb(0x4ec9b0),
            warning: rgb(0xdca54a),
            error: rgb(0xf14c4c),
            error_bg: rgb(0x3a1d1d),
            icon_blue: rgb(0x4fc1ff),
            icon_gold: rgb(0xe2c08d),
            icon_green: rgb(0x89d185),
            icon_teal: rgb(0x4ec9b0),
            icon_red: rgb(0xf48771),
            icon_purple: rgb(0xc586c0),
            icon_lblue: rgb(0x9cdcfe),
            icon_yellow: rgb(0xdcdcaa),
            syn_keyword: rgb(0x569cd6),
            syn_control: rgb(0xc586c0),
            syn_type: rgb(0x4ec9b0),
            syn_string: rgb(0xce9178),
            syn_comment: rgb(0x6a9955),
            syn_number: rgb(0xb5cea8),
            syn_directive: rgb(0x9b9b9b),
            syn_operator: rgb(0xd4d4d4),
        }
    }

    pub fn monokai() -> Self {
        Self {
            name: "Monokai",
            is_dark: true,
            bg: rgb(0x1e1f1c),
            surface: rgb(0x272822),
            surface_alt: rgb(0x34352e),
            editor_bg: rgb(0x272822),
            gutter_bg: rgb(0x22231e),
            border: rgb(0x414339),
            text: rgb(0xf8f8f2),
            text_muted: rgb(0x90908a),
            accent: rgb(0xa6e22e),
            accent_soft: rgb(0x3a4224),
            selection: rgb(0x49483e),
            current_line: rgb(0x32332b),
            paused_line: rgb(0x524618),
            status_bg: rgb(0x414339),
            status_fg: rgb(0xf8f8f2),
            success: rgb(0xa6e22e),
            warning: rgb(0xe6db74),
            error: rgb(0xf92672),
            error_bg: rgb(0x3d1e2a),
            icon_blue: rgb(0x66d9ef),
            icon_gold: rgb(0xe6db74),
            icon_green: rgb(0xa6e22e),
            icon_teal: rgb(0x66d9ef),
            icon_red: rgb(0xf92672),
            icon_purple: rgb(0xae81ff),
            icon_lblue: rgb(0x66d9ef),
            icon_yellow: rgb(0xfd971f),
            syn_keyword: rgb(0xf92672),
            syn_control: rgb(0xf92672),
            syn_type: rgb(0x66d9ef),
            syn_string: rgb(0xe6db74),
            syn_comment: rgb(0x75715e),
            syn_number: rgb(0xae81ff),
            syn_directive: rgb(0x75715e),
            syn_operator: rgb(0xf8f8f2),
        }
    }

    pub fn one_dark_pro() -> Self {
        Self {
            name: "One Dark Pro",
            is_dark: true,
            bg: rgb(0x21252b),
            surface: rgb(0x282c34),
            surface_alt: rgb(0x313640),
            editor_bg: rgb(0x282c34),
            gutter_bg: rgb(0x23272e),
            border: rgb(0x3b4048),
            text: rgb(0xabb2bf),
            text_muted: rgb(0x7f848e),
            accent: rgb(0x61afef),
            accent_soft: rgb(0x2c3e52),
            selection: rgb(0x3e4451),
            current_line: rgb(0x2f343e),
            paused_line: rgb(0x4e431c),
            status_bg: rgb(0x21252b),
            status_fg: rgb(0xabb2bf),
            success: rgb(0x98c379),
            warning: rgb(0xe5c07b),
            error: rgb(0xe06c75),
            error_bg: rgb(0x3d2226),
            icon_blue: rgb(0x61afef),
            icon_gold: rgb(0xe5c07b),
            icon_green: rgb(0x98c379),
            icon_teal: rgb(0x56b6c2),
            icon_red: rgb(0xe06c75),
            icon_purple: rgb(0xc678dd),
            icon_lblue: rgb(0x61afef),
            icon_yellow: rgb(0xd19a66),
            syn_keyword: rgb(0xc678dd),
            syn_control: rgb(0xc678dd),
            syn_type: rgb(0xe5c07b),
            syn_string: rgb(0x98c379),
            syn_comment: rgb(0x7f848e),
            syn_number: rgb(0xd19a66),
            syn_directive: rgb(0x8c92a0),
            syn_operator: rgb(0xabb2bf),
        }
    }

    pub fn dracula() -> Self {
        Self {
            name: "Dracula",
            is_dark: true,
            bg: rgb(0x21222c),
            surface: rgb(0x282a36),
            surface_alt: rgb(0x343746),
            editor_bg: rgb(0x282a36),
            gutter_bg: rgb(0x242631),
            border: rgb(0x44475a),
            text: rgb(0xf8f8f2),
            text_muted: rgb(0x8b95b8),
            accent: rgb(0xbd93f9),
            accent_soft: rgb(0x3d3556),
            selection: rgb(0x44475a),
            current_line: rgb(0x323544),
            paused_line: rgb(0x524822),
            status_bg: rgb(0x44475a),
            status_fg: rgb(0xf8f8f2),
            success: rgb(0x50fa7b),
            warning: rgb(0xf1fa8c),
            error: rgb(0xff5555),
            error_bg: rgb(0x3f2026),
            icon_blue: rgb(0x8be9fd),
            icon_gold: rgb(0xffb86c),
            icon_green: rgb(0x50fa7b),
            icon_teal: rgb(0x8be9fd),
            icon_red: rgb(0xff5555),
            icon_purple: rgb(0xbd93f9),
            icon_lblue: rgb(0x8be9fd),
            icon_yellow: rgb(0xf1fa8c),
            syn_keyword: rgb(0xff79c6),
            syn_control: rgb(0xff79c6),
            syn_type: rgb(0x8be9fd),
            syn_string: rgb(0xf1fa8c),
            syn_comment: rgb(0x6272a4),
            syn_number: rgb(0xbd93f9),
            syn_directive: rgb(0x6272a4),
            syn_operator: rgb(0xf8f8f2),
        }
    }

    pub fn blazer() -> Self {
        Self {
            name: "Blazer",
            is_dark: true,
            bg: rgb(0x09121c),
            surface: rgb(0x0f1e2e),
            surface_alt: rgb(0x16293d),
            editor_bg: rgb(0x0d1926),
            gutter_bg: rgb(0x0a1521),
            border: rgb(0x20374f),
            text: rgb(0xd9e6f2),
            text_muted: rgb(0x7e94ab),
            accent: rgb(0x7a7ab8),
            accent_soft: rgb(0x1f2b47),
            selection: rgb(0x243b55),
            current_line: rgb(0x132436),
            paused_line: rgb(0x463d19),
            status_bg: rgb(0x16293d),
            status_fg: rgb(0xd9e6f2),
            success: rgb(0xbddbbd),
            warning: rgb(0xdbdbbd),
            error: rgb(0xd97a7a),
            error_bg: rgb(0x2e171f),
            icon_blue: rgb(0x8fb8e6),
            icon_gold: rgb(0xdbdbbd),
            icon_green: rgb(0xbddbbd),
            icon_teal: rgb(0xbddbdb),
            icon_red: rgb(0xe08585),
            icon_purple: rgb(0xb87ab8),
            icon_lblue: rgb(0xbddbdb),
            icon_yellow: rgb(0xdbdbbd),
            syn_keyword: rgb(0x7a7ab8),
            syn_control: rgb(0xb87ab8),
            syn_type: rgb(0xbddbdb),
            syn_string: rgb(0xbddbbd),
            syn_comment: rgb(0x6e7b89),
            syn_number: rgb(0xb87ab8),
            syn_directive: rgb(0x8a99b0),
            syn_operator: rgb(0xd9e6f2),
        }
    }

    pub fn qb64_super_dark_blue() -> Self {
        let mut base = Self::vs_dark_plus();
        base.name = "QB64 Super Dark Blue";
        base.editor_bg = rgb(0x000027);
        base.gutter_bg = rgb(0x00001e);
        base.current_line = rgb(0x0a0a3d);
        base.selection = rgb(0x1c3a6e);
        base.syn_type = rgb(0x3fb1cb);
        base.syn_keyword = rgb(0x7faccb);
        base.syn_control = rgb(0xb070b0);
        base.syn_string = rgb(0x55ce55);
        base.syn_comment = rgb(0x808080);
        base.syn_number = rgb(0xb070b0);
        base.syn_directive = rgb(0x808080);
        base.syn_operator = rgb(0xd8d8d8);
        base
    }

    pub fn nord() -> Self {
        Self {
            name: "Nord",
            is_dark: true,
            bg: rgb(0x242933),
            surface: rgb(0x2e3440),
            surface_alt: rgb(0x3b4252),
            editor_bg: rgb(0x2e3440),
            gutter_bg: rgb(0x292e39),
            border: rgb(0x434c5e),
            text: rgb(0xd8dee9),
            text_muted: rgb(0x8c98ad),
            accent: rgb(0x88c0d0),
            accent_soft: rgb(0x3b4a59),
            selection: rgb(0x434c5e),
            current_line: rgb(0x353c4a),
            paused_line: rgb(0x544b28),
            status_bg: rgb(0x3b4252),
            status_fg: rgb(0xd8dee9),
            success: rgb(0xa3be8c),
            warning: rgb(0xebcb8b),
            error: rgb(0xbf616a),
            error_bg: rgb(0x3d262b),
            icon_blue: rgb(0x81a1c1),
            icon_gold: rgb(0xebcb8b),
            icon_green: rgb(0xa3be8c),
            icon_teal: rgb(0x8fbcbb),
            icon_red: rgb(0xbf616a),
            icon_purple: rgb(0xb48ead),
            icon_lblue: rgb(0x88c0d0),
            icon_yellow: rgb(0xebcb8b),
            syn_keyword: rgb(0x81a1c1),
            syn_control: rgb(0xb48ead),
            syn_type: rgb(0x8fbcbb),
            syn_string: rgb(0xa3be8c),
            syn_comment: rgb(0x7e8ca8),
            syn_number: rgb(0xb48ead),
            syn_directive: rgb(0x8fa0be),
            syn_operator: rgb(0xd8dee9),
        }
    }

    pub fn ubuntu() -> Self {
        let mut base = Self::vs_dark_plus();
        base.name = "Ubuntu";
        base.editor_bg = rgb(0x300a24);
        base.gutter_bg = rgb(0x26081c);
        base.current_line = rgb(0x401231);
        base.selection = rgb(0x632550);
        base.accent = rgb(0xe95420);
        base.status_bg = rgb(0x77216f);
        base.syn_type = rgb(0x34e2e2);
        base.syn_keyword = rgb(0x729fcf);
        base.syn_control = rgb(0xad7fa8);
        base.syn_string = rgb(0x8ae234);
        base.syn_comment = rgb(0x9a8a94);
        base.syn_number = rgb(0xad7fa8);
        base.syn_directive = rgb(0x9a8a94);
        base.syn_operator = rgb(0xeeeeec);
        base
    }

    pub fn vs_blue() -> Self {
        Self {
            name: "VS Blue",
            is_dark: false,
            bg: rgb(0xcbd6ec),
            surface: rgb(0xd8e1f2),
            surface_alt: rgb(0xbccae6),
            editor_bg: rgb(0xffffff),
            gutter_bg: rgb(0xf3f6fc),
            border: rgb(0x9aaed4),
            text: rgb(0x1b1b1b),
            text_muted: rgb(0x4f5b70),
            accent: rgb(0x3e5896),
            accent_soft: rgb(0xb3c5e6),
            selection: rgb(0xadd6ff),
            current_line: rgb(0xf0f4fb),
            paused_line: rgb(0xfff1b8),
            status_bg: rgb(0x3e5896),
            status_fg: rgb(0xffffff),
            success: rgb(0x107c10),
            warning: rgb(0x9e6300),
            error: rgb(0xc42b1c),
            error_bg: rgb(0xfde7e9),
            icon_blue: rgb(0x005fb8),
            icon_gold: rgb(0x9c6500),
            icon_green: rgb(0x107c10),
            icon_teal: rgb(0x007a78),
            icon_red: rgb(0xc42b1c),
            icon_purple: rgb(0x7b3fa0),
            icon_lblue: rgb(0x0066b8),
            icon_yellow: rgb(0x9a6700),
            syn_keyword: rgb(0x0000ff),
            syn_control: rgb(0x8f08c4),
            syn_type: rgb(0x2b91af),
            syn_string: rgb(0xa31515),
            syn_comment: rgb(0x008000),
            syn_number: rgb(0x098658),
            syn_directive: rgb(0x808080),
            syn_operator: rgb(0x1b1b1b),
        }
    }

    pub fn vs_light() -> Self {
        Self {
            name: "VS Light",
            is_dark: false,
            bg: rgb(0xf3f3f3),
            surface: rgb(0xececec),
            surface_alt: rgb(0xe0e0e0),
            editor_bg: rgb(0xffffff),
            gutter_bg: rgb(0xf8f8f8),
            border: rgb(0xd0d0d0),
            text: rgb(0x1e1e1e),
            text_muted: rgb(0x616161),
            accent: rgb(0x005fb8),
            accent_soft: rgb(0xd0e3f7),
            selection: rgb(0xadd6ff),
            current_line: rgb(0xf3f6fa),
            paused_line: rgb(0xfff1b8),
            status_bg: rgb(0x005fb8),
            status_fg: rgb(0xffffff),
            success: rgb(0x107c10),
            warning: rgb(0xb4690e),
            error: rgb(0xc42b1c),
            error_bg: rgb(0xfde7e9),
            icon_blue: rgb(0x005fb8),
            icon_gold: rgb(0x9c6500),
            icon_green: rgb(0x107c10),
            icon_teal: rgb(0x007a78),
            icon_red: rgb(0xc42b1c),
            icon_purple: rgb(0x7b3fa0),
            icon_lblue: rgb(0x0066b8),
            icon_yellow: rgb(0x9a6700),
            syn_keyword: rgb(0x0000ff),
            syn_control: rgb(0xaf00db),
            syn_type: rgb(0x267f99),
            syn_string: rgb(0xa31515),
            syn_comment: rgb(0x008000),
            syn_number: rgb(0x098658),
            syn_directive: rgb(0x808080),
            syn_operator: rgb(0x1e1e1e),
        }
    }

    pub fn token_color(&self, kind: TokenKind) -> Rgba {
        match kind {
            TokenKind::Keyword => self.syn_keyword,
            TokenKind::Type => self.syn_type,
            TokenKind::String => self.syn_string,
            TokenKind::Comment => self.syn_comment,
            TokenKind::Number => self.syn_number,
            TokenKind::Directive => self.syn_directive,
            TokenKind::Operator => self.syn_operator,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_resolve_by_exact_name() {
        assert_eq!(Theme::ALL_NAMES.len(), 10);
        for &name in Theme::ALL_NAMES {
            let t = Theme::by_name(name);
            assert_eq!(t.name, name);
        }
        assert!(!Theme::by_name("VS Blue").is_dark);
        assert!(!Theme::by_name("VS Light").is_dark);
        assert!(Theme::by_name("QB64 Super Dark Blue").is_dark);
        assert!(Theme::by_name("Ubuntu").is_dark);
    }
}
