mod anyhow_result {
    pub type R<T> = std::result::Result<T, gpui::private::anyhow::Error>;
}

// Startup splash shown at startup: a borderless,
// transparent 460x360 window with a rounded, shadowed card holding the
// composed logo + wordmark (light or dark artwork chosen from the OS theme).

use gpui::{
    div, img, point, prelude::*, px, size, App, AppContext, Bounds, BoxShadow,
    Context, IntoElement, ObjectFit, Render, Rgba, StyledImage, Window, WindowBounds,
    WindowKind, WindowOptions,
};

pub const SPLASH_W: f32 = 540.0; // 460 card + 40 transparent padding each side
pub const SPLASH_H: f32 = 440.0; // 360 card + 40 transparent padding each side

#[cfg(windows)]
mod dwm {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: Hwnd, attr: u32, value: *const c_void, size: u32) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut RECT) -> i32;
        #[cfg(target_pointer_width = "64")]
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn GetWindowLongW(hwnd: Hwnd, index: i32) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn SetWindowLongW(hwnd: Hwnd, index: i32, value: isize) -> isize;
        fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    #[repr(C)]
    struct RECT {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    // GetWindowLongPtrW / SetWindowLongPtrW are exported only by 64-bit user32;
    // 32-bit Windows exports GetWindowLongW / SetWindowLongW instead.
    #[cfg(target_pointer_width = "32")]
    use self::{GetWindowLongW as GetWindowLongPtrW, SetWindowLongW as SetWindowLongPtrW};

    struct Search {
        pid: u32,
        found: Vec<Hwnd>,
    }

    unsafe extern "system" fn collect(hwnd: Hwnd, lparam: isize) -> i32 {
        let s = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == s.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            s.found.push(hwnd);
        }
        1
    }

    /// Turn off the native Windows rectangular shadow/border on the splash popup so only
    /// the rounded GPUI card shadow is visible (no double shadow).
    pub fn disable_native_shadow_on_splash() {
        let mut s = Search {
            pid: std::process::id(),
            found: Vec::new(),
        };
        unsafe { EnumWindows(collect, &mut s as *mut Search as isize) };
        for hwnd in s.found {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { GetWindowRect(hwnd, &mut r) };
            let w = (r.right - r.left) as f32;
            let h = (r.bottom - r.top) as f32;
            // Splash is the only ~460x360 (aspect 1.28) window; skip anything else.
            if h <= 0.0 || (w / h - 540.0 / 440.0).abs() > 0.05 {
                continue;
            }
            unsafe {
                // Drop WS_BORDER / WS_DLGFRAME if present.
                let style = GetWindowLongPtrW(hwnd, -16);
                SetWindowLongPtrW(hwnd, -16, style & !(0x0080_0000 | 0x0040_0000));
                let disabled: u32 = 1; // DWMNCRP_DISABLED
                DwmSetWindowAttribute(hwnd, 2, &disabled as *const u32 as *const c_void, 4);
                let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
                DwmSetWindowAttribute(hwnd, 34, &none as *const u32 as *const c_void, 4);
                let no_round: u32 = 1; // DWMWCP_DONOTROUND
                DwmSetWindowAttribute(hwnd, 33, &no_round as *const u32 as *const c_void, 4);
                // SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0004 | 0x0010 | 0x0020);
            }
        }
    }
}

pub struct SplashView {
    dark: bool,
    #[cfg_attr(not(windows), allow(dead_code))]
    native_shadow_checked: bool,
}

/// OS (not app) light/dark preference from the registry.
pub fn system_is_dark() -> bool {
    #[cfg(windows)]
    {
        let mut reg = std::process::Command::new("reg.exe");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            reg.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = reg
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .output();
        if let Ok(out) = out {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Some(pos) = text.find("0x") {
                let hex: String = text[pos + 2..]
                    .chars()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .collect();
                if let Ok(v) = u32::from_str_radix(&hex, 16) {
                    return v == 0;
                }
            }
        }
    }
    true
}

fn rgba_hex(rgb: u32, alpha: u8) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: alpha as f32 / 255.0,
    }
}

impl Render for SplashView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(windows)]
        if !self.native_shadow_checked {
            self.native_shadow_checked = true;
            dwm::disable_native_shadow_on_splash();
        }
        let (surface, border) = if self.dark {
            (0x1E1E1E, 0x3F3F46)
        } else {
            (0xF3F3F3, 0xD0D0D0)
        };
        let art = if self.dark {
            "brand/splash-dark.png"
        } else {
            "brand/splash-light.png"
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba_hex(0x000000, 0x00))
            .child(
                div()
                    .w(px(460.0))
                    .h(px(360.0))
                    .flex_shrink_0()
                    .rounded(px(16.0))
                    .bg(rgba_hex(surface, 0xff))
                    .border_1()
                    .border_color(rgba_hex(border, 0xff))
                    .shadow(vec![BoxShadow {
                        color: rgba_hex(0x000000, 0x59).into(), // ~0.35 alpha
                        offset: point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(art)
                            .w(px(280.0))
                            .h(px(280.0))
                            .object_fit(ObjectFit::Contain),
                    ),
            )
    }
}

/// Opens the splash window centered on screen.
pub fn open_splash(cx: &mut App) -> gpui::Task<anyhow_result::R<gpui::WindowHandle<SplashView>>> {
    let bounds = Bounds::centered(None, size(px(SPLASH_W), px(SPLASH_H)), cx);
    let dark = system_is_dark();
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            kind: WindowKind::PopUp,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |_, cx| cx.new(|_| SplashView { dark, native_shadow_checked: false }),
    )

}

