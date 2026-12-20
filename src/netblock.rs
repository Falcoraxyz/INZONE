//! Network-level ad and tracker blocking. wry hands out the raw WebView2
//! interfaces on Windows (`WebViewExtWindows::webview()`), so a request
//! handler can refuse ad and tracker hosts before anything is fetched: no
//! bytes, nothing to render, nothing to slow the page down.

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST, ICoreWebView2Environment,
};
use webview2_com::WebResourceRequestedEventHandler;
use windows_core::{HSTRING, PWSTR};
use wry::WebViewExtWindows;

use crate::filters::FilterSet;
use crate::logic;

/// The live state of blocking for one pane: whether it is on, and how many
/// requests it has stopped. Shared with that pane's WebView2 event handler.
#[derive(Clone)]
pub struct Blocker {
    on: Arc<AtomicBool>,
    blocked: Arc<AtomicUsize>,
}

impl Blocker {
    pub fn new(on: bool) -> Self {
        Self {
            on: Arc::new(AtomicBool::new(on)),
            blocked: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    pub fn count(&self) -> usize {
        self.blocked.load(Ordering::Relaxed)
    }
}

/// Start watching one webview's requests. Cheap when blocking is off: the
/// handler checks a flag and returns. `filters` is the loaded filter lists
/// and `page_host` the site the pane is showing, kept current by the app and
/// read here for `$domain` rules.
pub fn attach(
    wv: &wry::WebView,
    blocker: &Blocker,
    filters: Arc<FilterSet>,
    page_host: Arc<Mutex<String>>,
) -> windows_core::Result<()> {
    let core = wv.webview();
    let environment: ICoreWebView2Environment = wv.environment();

    unsafe {
        core.AddWebResourceRequestedFilter(
            &HSTRING::from("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;

        let on = blocker.on.clone();
        let blocked = blocker.blocked.clone();
        let mut token = Default::default();
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                if !on.load(Ordering::Relaxed) {
                    return Ok(());
                }
                // The page itself is never blocked, only what it pulls in.
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                args.ResourceContext(&mut context)?;
                if context == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                    return Ok(());
                }
                let request = args.Request()?;
                let mut uri = PWSTR::null();
                request.Uri(&mut uri)?;
                let url = if uri.is_null() {
                    String::new()
                } else {
                    uri.to_string().unwrap_or_default()
                };
                let host = url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()));
                let page = page_host
                    .lock()
                    .map(|h| h.clone())
                    .unwrap_or_default();
                // The filter engine knows what kind of thing is asked for:
                // $image and $script rules must not be confused.
                let request_type = match context {
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xhr",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "fetch",
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                    _ => "other",
                };
                let source = if page.is_empty() {
                    String::new()
                } else {
                    format!("https://{page}/")
                };
                let listed = host
                    .as_deref()
                    .map(logic::is_tracker_host)
                    .unwrap_or(false);
                if listed || filters.blocks(&url, &source, request_type) {
                    blocked.fetch_add(1, Ordering::Relaxed);
                    let response = environment.CreateWebResourceResponse(
                        None,
                        403,
                        &HSTRING::from("Blocked"),
                        &HSTRING::from("Content-Type: text/plain"),
                    )?;
                    args.SetResponse(&response)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
