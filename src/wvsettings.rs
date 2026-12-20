//! WebView2 settings Search sets itself, on top of what wry exposes:
//! whether the built-in password manager may save and fill sign-ins, and
//! whether ordinary form fields are remembered.
//!
//! Everything stays in this PC's WebView2 profile, encrypted by Windows
//! (DPAPI) - nothing leaves the machine, and "Clear cookies & data" in
//! Settings wipes it with the rest of the profile data.

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings4,
};
use windows_core::Interface;
use wry::WebViewExtWindows;

/// Turn the password manager and form autofill on or off for one webview.
pub fn apply(wv: &wry::WebView, passwords: bool, autofill: bool) -> windows_core::Result<()> {
    let core = wv.webview();
    let settings = unsafe { core.Settings()? };
    if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
        unsafe {
            s4.SetIsPasswordAutosaveEnabled(passwords)?;
            s4.SetIsGeneralAutofillEnabled(autofill)?;
        }
    }
    Ok(())
}
