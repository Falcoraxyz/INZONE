//! Whether a page is making sound, and whether it is muted: WebView2's own
//! state, read through the raw interface wry hands out.

use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
use windows_core::{BOOL, Interface};
use wry::WebViewExtWindows;

/// (is playing audio, is muted) for one webview. A runtime too old to say
/// reads as quiet and unmuted.
pub fn state(wv: &wry::WebView) -> (bool, bool) {
    let core = wv.webview();
    let Ok(core8) = core.cast::<ICoreWebView2_8>() else {
        return (false, false);
    };
    let mut playing = BOOL::default();
    let mut muted = BOOL::default();
    unsafe {
        let _ = core8.IsDocumentPlayingAudio(&mut playing);
        let _ = core8.IsMuted(&mut muted);
    }
    (playing.as_bool(), muted.as_bool())
}

pub fn set_muted(wv: &wry::WebView, muted: bool) {
    let core = wv.webview();
    if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = core8.SetIsMuted(muted);
        }
    }
}
