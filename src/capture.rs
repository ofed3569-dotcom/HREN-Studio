// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::Result;
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::{Win32::UI::Shell::SHCreateStreamOnFileEx, core::HSTRING};
use wry::WebViewExtWindows;
pub fn frame(view: &wry::WebView, path: &std::path::Path) -> Result<()> {
    // Capture only the application's own rendered web content into a new PNG.
    let stream =
        unsafe { SHCreateStreamOnFileEx(&HSTRING::from(path.as_os_str()), 0x1011, 0, true, None)? };
    let web = unsafe { view.controller().CoreWebView2()? };
    CapturePreviewCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            unsafe {
                web.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &handler,
                )?;
            }
            Ok(())
        }),
        Box::new(|result| result),
    )?;
    Ok(())
}
