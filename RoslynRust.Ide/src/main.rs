#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod assets;
mod dropdown;
mod editor;
mod embedded_host;
mod find;
mod host_client;
mod markdown_view;
mod menus;
mod modal_views;
mod modals;
mod output_view;
mod protocol;
mod samples;
mod scrollbar;
mod settings;
mod splash;
mod syntax;
mod theme;
mod workspace;

use app::IdeApp;
use gpui::{
    px, size, AnyWindowHandle, App, AppContext, Bounds, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions,
};
use std::time::Duration;

/// Headless diagnostics: --print-host-path[=FILE] / --extract-host-only[=FILE]
/// resolves (and, for a single-file Release, extracts) the Core host, writes its
/// path to FILE or stdout, and exits without opening any window.
fn handle_print_host_path() -> bool {
    let mut requested = false;
    let mut out_file: Option<std::path::PathBuf> = None;
    for arg in std::env::args_os().skip(1) {
        let s = arg.to_string_lossy().to_string();
        for flag in ["--print-host-path", "--extract-host-only"] {
            if s == flag {
                requested = true;
            } else if let Some(rest) = s.strip_prefix(&format!("{flag}=")) {
                requested = true;
                out_file = Some(std::path::PathBuf::from(rest));
            }
        }
    }
    if !requested {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        // GUI subsystem: attach to the parent console so stdout is visible when run from a shell.
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        AttachConsole(u32::MAX); // ATTACH_PARENT_PROCESS
    }
    let (text, code) = match host_client::find_host_executable() {
        Some(p) => (p.display().to_string(), 0),
        None => ("host not found".to_string(), 1),
    };
    if let Some(f) = out_file {
        let _ = std::fs::write(f, &text);
    }
    println!("{text}");
    std::process::exit(code);
}

fn main() {
    if handle_print_host_path() {
        return;
    }
    gpui_platform::application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            // Splash first (as in the reference app), then the main window after 2 s.
            // Both window creations are awaited so neither task is dropped early, and the
            // splash is only closed once the main window exists.
            let splash_task = splash::open_splash(cx);
            cx.spawn(async move |cx| {
                let splash: Option<AnyWindowHandle> = splash_task.await.ok().map(|h| h.into());
                if splash.is_some() {
                    cx.background_executor()
                        .timer(Duration::from_millis(2000))
                        .await;
                }
                let main_task = cx.update(|cx| {
                    let bounds = Bounds::centered(None, size(px(1400.0), px(880.0)), cx);
                    cx.open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            titlebar: Some(TitlebarOptions {
                                title: Some(SharedString::from("RoslynRust IDE")),
                                // Hide the native caption so the themed custom titlebar is drawn.
                                appears_transparent: true,
                                ..Default::default()
                            }),
                            window_min_size: Some(size(px(720.0), px(420.0))),
                            ..Default::default()
                        },
                        |window, cx| {
                            cx.new(|cx| {
                                let mut app = IdeApp::new(window, cx);
                                app.open_startup_args(cx);
                                app
                            })
                        },
                    )
                });
                let main = main_task.await.ok();
                cx.update(|cx| {
                    if let Some(main) = main {
                        let _ = main.update(cx, |_, window, _| window.activate_window());
                    }
                    if let Some(splash) = splash {
                        let _ = splash.update(cx, |_, window, _| window.remove_window());
                    }
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            })
            .detach();
        });
}
