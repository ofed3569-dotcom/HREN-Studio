// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::{Context, Result, ensure};
use hren_studio::studio::{Files, Studio};
use http::{Request, Response, Uri, header};
use serde_json::{Value, json};
use std::{borrow::Cow, path::PathBuf, sync::Arc};
use tao::{
    dpi::{LogicalSize, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Icon, Theme, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

#[cfg(feature = "preview")]
#[path = "capture.rs"]
mod capture;

const ORIGIN: &str = "https://hren.localhost";
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
type Reply = Response<Cow<'static, [u8]>>;

struct Dialogs(Option<PathBuf>);
impl Files for Dialogs {
    fn choose(&self, extension: &str, save: bool) -> Option<PathBuf> {
        if let Some(dir) = &self.0 {
            return Some(dir.join(format!("Sample.{extension}")));
        }
        let dialog = rfd::FileDialog::new().add_filter(
            match extension {
                "hren" => "HREN Studio",
                "expert" => "HREN Expert",
                "txt" => "Text corpus",
                "vtt" => "WebVTT captions",
                "srt" => "SubRip subtitles",
                "safetensors" => "DeiT Tiny · Safetensors",
                "json" => "HREN Vision · JSON",
                _ => "CSV",
            },
            &[extension],
        );
        if save {
            dialog
                .set_file_name(format!(
                    "{}.{}",
                    if extension == "hren" {
                        "Project"
                    } else if extension == "json" {
                        "VisualTokens"
                    } else {
                        "Model"
                    },
                    extension
                ))
                .save_file()
        } else {
            dialog.pick_file()
        }
    }
    fn choose_folder(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.0 {
            return Some(dir.clone());
        }
        rfd::FileDialog::new().pick_folder()
    }
    fn choose_image(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.0 {
            return Some(dir.join("Sample.png"));
        }
        rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "bmp"])
            .pick_file()
    }
    fn choose_video(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.0 {
            return Some(dir.join("Sample.mp4"));
        }
        rfd::FileDialog::new()
            .add_filter("Local video", &["mp4", "mov", "avi"])
            .pick_file()
    }
}
fn local(uri: &Uri) -> bool {
    matches!(
        (uri.scheme_str(), uri.authority().map(|a| a.as_str())),
        (Some("hren"), Some("localhost")) | (Some("https"), Some("hren.localhost"))
    )
}
fn reply(status: u16, kind: &str, bytes: impl Into<Cow<'static, [u8]>>) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_SECURITY_POLICY, POLICY)
        .header("X-Content-Type-Options", "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(bytes.into())
        .unwrap()
}
fn serve(app: &Studio, r: &Request<Vec<u8>>, files: &dyn Files) -> Result<Reply> {
    ensure!(local(r.uri()), "origin");
    let path = r.uri().path();
    if r.method() == "GET" {
        let (mime, asset) = match path {
            "/" => ("text/html; charset=utf-8", include_str!("../ui/index.html")),
            "/app.css" => ("text/css", include_str!("../ui/app.css")),
            "/builder.css" => ("text/css", include_str!("../ui/builder.css")),
            "/graph-model.js" => ("text/javascript", include_str!("../ui/graph-model.js")),
            "/view-model.mjs" => ("text/javascript", include_str!("../ui/view-model.mjs")),
            "/views.mjs" => ("text/javascript", include_str!("../ui/views.mjs")),
            "/desktop-api.mjs" => ("text/javascript", include_str!("../ui/desktop-api.mjs")),
            "/messages.mjs" => ("text/javascript", include_str!("../ui/messages.mjs")),
            "/builder.js" => ("text/javascript", include_str!("../ui/builder.js")),
            "/app.js" => ("text/javascript", include_str!("../ui/app.js")),
            "/copyright.txt" => ("text/plain; charset=utf-8", include_str!("../COPYRIGHT")),
            "/license.txt" => ("text/plain; charset=utf-8", include_str!("../LICENSE")),
            "/notices.txt" => (
                "text/plain; charset=utf-8",
                include_str!("../THIRD-PARTY-NOTICES.txt"),
            ),
            "/mark.svg" => ("image/svg+xml", include_str!("../assets/mark.svg")),
            #[cfg(feature = "preview")]
            "/preview.js" => ("text/javascript", include_str!("../tests/preview.js")),
            _ => return Ok(reply(404, "text/plain", "Missing asset".as_bytes())),
        };
        return Ok(reply(200, mime, asset.as_bytes()));
    }
    ensure!(
        r.method() == "POST"
            && r.headers()
                .get(header::ORIGIN)
                .is_some_and(|o| o == ORIGIN || o == "hren://localhost")
            && r.headers()
                .get(header::CONTENT_TYPE)
                .is_some_and(|t| t == "application/json"),
        "origin"
    );
    ensure!(r.body().len() <= 512 * 1024, "size");
    let cmd = path.strip_prefix("/api/").context("unknown")?;
    let payload: Value = serde_json::from_slice(r.body()).context("input")?;
    let answer = app.request(cmd, &payload, files)?;
    Ok(reply(
        200,
        "application/json",
        serde_json::to_vec(&json!({"ok":answer}))?,
    ))
}
fn error(e: anyhow::Error) -> Reply {
    let key = e.to_string();
    let msg = if key.len() < 48 && key.bytes().all(|c| c.is_ascii_lowercase() || c == b'_') {
        key.as_str()
    } else {
        "runtime"
    };
    reply(
        400,
        "application/json",
        json!({"error":msg}).to_string().into_bytes(),
    )
}

pub fn launch() -> Result<()> {
    let smoke = std::env::args_os().any(|a| a == "--smoke");
    #[cfg(feature = "preview")]
    let preview = std::env::var_os("HREN_PREVIEW").map(PathBuf::from);
    #[cfg(not(feature = "preview"))]
    let preview: Option<PathBuf> = None;
    let home = if let Some(dir) = &preview {
        std::fs::create_dir_all(dir)?;
        ensure!(
            std::fs::read_dir(dir)?.all(|entry| entry.is_ok_and(|e| e.file_name() == "errors.log")),
            "Preview needs an empty directory"
        );
        #[cfg(feature = "preview")]
        {
            let corpus = (0..12)
                .map(|n| {
                    format!(
                        "topic{n} alpha beta gamma delta epsilon zeta eta {}\n",
                        "local expert learns signals ".repeat(4)
                    )
                })
                .collect::<String>();
            std::fs::write(dir.join("Sample.txt"), corpus)?;
        }
        dir.join("profile")
    } else if smoke {
        std::env::temp_dir().join(format!("hren-smoke-{}", std::process::id()))
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing local profile")?)
            .join("HREN Studio")
    };
    let app = Arc::new(Studio::new(&home)?);
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("studio.lock"))?;
    lock.try_lock().context("HREN Studio is already open")?;
    let mut context = WebContext::new(Some(home.join("webview")));
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let icon = Icon::from_resource(1, Some(PhysicalSize::new(64, 64)))?;
    let window = WindowBuilder::new()
        .with_title("HREN Studio")
        .with_window_icon(Some(icon.clone()))
        .with_taskbar_icon(Some(icon))
        .with_theme(Some(Theme::Dark))
        .with_inner_size(LogicalSize::new(1240., 780.))
        .with_min_inner_size(LogicalSize::new(740., 400.))
        .with_visible(false)
        .build(&event_loop)?;
    #[cfg(feature = "preview")]
    let scale = if preview.is_some() {
        let size = std::env::var("HREN_VIEW").unwrap_or_else(|_| "1366x768x100".into());
        let dims: Vec<u32> = size.split('x').map(str::parse).collect::<Result<_, _>>()?;
        ensure!(
            dims.len() == 3 && (100..=150).contains(&dims[2]),
            "Invalid preview size"
        );
        window.set_inner_size(PhysicalSize::new(dims[0], dims[1]));
        dims[2] as f64 / 100.0 / window.scale_factor()
    } else {
        1.
    };
    if preview.is_none()
        && let Some(monitor) = window.current_monitor()
    {
        let screen = monitor.size().to_logical::<f64>(window.scale_factor());
        if screen.width < 1280. || screen.height < 850. {
            window.set_maximized(true);
        }
    }
    let proxy = event_loop.create_proxy();
    let handler = Arc::clone(&app);
    let dialogs = Arc::new(Dialogs(preview.clone()));
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_asynchronous_custom_protocol("hren".into(), move |_, request, responder| {
            let handler = Arc::clone(&handler);
            let files = Arc::clone(&dialogs);
            std::thread::spawn(move || {
                let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    serve(&handler, &request, &*files)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("runtime")))
                .unwrap_or_else(error);
                responder.respond(response);
            });
        })
        .with_ipc_handler(move |req| {
            if local(req.uri()) && req.body().len() < 4096 {
                let _ = proxy.send_event(req.into_body());
            }
        })
        .with_url("hren://localhost/")
        .with_https_scheme(true)
        .with_navigation_handler(|s| {
            s.parse()
                .is_ok_and(|uri: Uri| local(&uri) && uri.path() == "/")
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_background_color((20, 23, 30, 255))
        .with_general_autofill_enabled(false)
        .with_devtools(false)
        .with_browser_accelerator_keys(false)
        .with_initialization_script(if preview.is_some() {
            if std::env::var_os("HREN_WALKTHROUGH").is_some() {
                "window.previewMode='walkthrough'"
            } else {
                "window.previewMode=true"
            }
        } else {
            ""
        })
        .build(&window)?;
    #[cfg(feature = "preview")]
    if preview.is_some() {
        web.zoom(scale)?;
    }
    window.set_visible(true);
    let mut ready = false;
    event_loop.run(move |event, _, flow| {
        let _keep_alive = (&context, &lock);
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if ready {
                    let _ = web.evaluate_script("window.requestExit()");
                } else {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(msg) => match msg.as_str() {
                "ready" => {
                    ready = true;
                    if smoke {
                        println!("HREN Studio ready");
                        *flow = ControlFlow::Exit;
                    }
                }
                "exit" => {
                    app.shutdown();
                    *flow = ControlFlow::Exit;
                }
                "dark" => window.set_theme(Some(Theme::Dark)),
                "light" => window.set_theme(Some(Theme::Light)),
                #[cfg(feature = "preview")]
                _ if preview.is_some() => {
                    let dir = preview.as_ref().unwrap();
                    if let Some(name) = msg.strip_prefix("frame:")
                        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    {
                        match capture::frame(&web, &dir.join(format!("{name}.png"))) {
                            Ok(()) => {
                                let _ = web.evaluate_script("window.frameDone()");
                            }
                            Err(e) => {
                                eprintln!("{e}");
                                *flow = ControlFlow::Exit;
                            }
                        }
                    } else if let Some(report) = msg.strip_prefix("report:") {
                        let _ = std::fs::write(dir.join("report.json"), report);
                        app.shutdown();
                        *flow = ControlFlow::Exit;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_protocol() {
        for u in [
            "http://hren.localhost/",
            "https://hren.localhost.evil/",
            "https://localhost/",
            "hren://other/",
        ] {
            assert!(!local(&u.parse().unwrap()));
        }
        let s = Studio::default();
        for origin in ["https://unrelated.invalid", "null", ""] {
            let r = Request::post("hren://localhost/api/new")
                .header("origin", origin)
                .header("content-type", "application/json")
                .body(b"{}".to_vec())
                .unwrap();
            assert!(serve(&s, &r, &Dialogs(None)).is_err());
        }
    }
}
