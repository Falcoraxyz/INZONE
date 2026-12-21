//! Download progress and control through WebView2's own download operation.
//! wry only reports started and completed; the operation behind them knows
//! the bytes, and can pause, resume or cancel.
//!
//! Operations live in a thread-local map keyed by an id: COM interfaces
//! belong to this thread, and the app asks for pause or resume by that id.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, ICoreWebView2DownloadOperation, ICoreWebView2_4,
};
use webview2_com::{
    BytesReceivedChangedEventHandler, DownloadStartingEventHandler, StateChangedEventHandler,
};
use windows_core::{Interface, PWSTR};
use wry::WebViewExtWindows;

use crate::app::{Bus, UiEvent, push_event};

struct Operation {
    url: String,
    op: ICoreWebView2DownloadOperation,
    paused: bool,
}

thread_local! {
    static OPERATIONS: RefCell<HashMap<u64, Operation>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// Pause or resume a running download. False when it is no longer there.
pub fn set_paused(id: u64, paused: bool) -> bool {
    OPERATIONS.with(|ops| {
        let mut ops = ops.borrow_mut();
        let Some(operation) = ops.get_mut(&id) else {
            return false;
        };
        let result = unsafe {
            if paused {
                operation.op.Pause()
            } else {
                operation.op.Resume()
            }
        };
        if result.is_ok() {
            operation.paused = paused;
            true
        } else {
            false
        }
    })
}

/// Cancel a running download.
pub fn cancel(id: u64) -> bool {
    OPERATIONS.with(|ops| {
        ops.borrow()
            .get(&id)
            .map(|o| unsafe { o.op.Cancel().is_ok() })
            .unwrap_or(false)
    })
}

/// Whether this operation was paused by the app.
pub fn is_paused(id: u64) -> bool {
    OPERATIONS.with(|ops| {
        ops.borrow()
            .get(&id)
            .map(|o| o.paused)
            .unwrap_or(false)
    })
}

/// Drop an operation the app is done with.
pub fn forget(id: u64) {
    OPERATIONS.with(|ops| {
        ops.borrow_mut().remove(&id);
    });
}

/// Drop any operation for this address: a finished download reports only its URL.
pub fn forget_url(url: &str) {
    OPERATIONS.with(|ops| {
        ops.borrow_mut().retain(|_, o| o.url != url);
    });
}

/// Watch one webview's downloads: each gets an id the app can pause or resume.
pub fn attach(
    wv: &wry::WebView,
    bus: Rc<RefCell<Bus>>,
    ctx: eframe::egui::Context,
) -> windows_core::Result<()> {
    // DownloadStarting arrived with WebView2 1.0.1108, on ICoreWebView2_4.
    let core: ICoreWebView2_4 = wv.webview().cast()?;
    let mut token = 0i64;
    unsafe {
        core.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_sender, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let op = args.DownloadOperation()?;
                let mut uri = PWSTR::null();
                op.Uri(&mut uri)?;
                let url = if uri.is_null() {
                    String::new()
                } else {
                    uri.to_string().unwrap_or_default()
                };
                let id = NEXT.with(|n| {
                    let v = n.get();
                    n.set(v + 1);
                    v
                });
                OPERATIONS.with(|ops| {
                    ops.borrow_mut().insert(
                        id,
                        Operation {
                            url: url.clone(),
                            op: op.clone(),
                            paused: false,
                        },
                    );
                });
                push_event(
                    &bus,
                    &ctx,
                    UiEvent::DownloadOperation {
                        url: url.clone(),
                        op: id,
                    },
                );

                // How much has arrived.
                let mut progress_token = 0i64;
                let (progress_bus, progress_ctx) = (bus.clone(), ctx.clone());
                op.add_BytesReceivedChanged(
                    &BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                        if let Some(sender) = sender {
                            let (mut received, mut total) = (0i64, 0i64);
                            let _ = sender.BytesReceived(&mut received);
                            let _ = sender.TotalBytesToReceive(&mut total);
                            push_event(
                                &progress_bus,
                                &progress_ctx,
                                UiEvent::DownloadProgress {
                                    op: id,
                                    received,
                                    total,
                                },
                            );
                        }
                        Ok(())
                    })),
                    &mut progress_token,
                )?;

                // Whether it is still running.
                let mut state_token = 0i64;
                let (state_bus, state_ctx) = (bus.clone(), ctx.clone());
                op.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |sender, _| {
                        if let Some(sender) = sender {
                            let mut state = COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                            let _ = sender.State(&mut state);
                            let done = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                            push_event(
                                &state_bus,
                                &state_ctx,
                                UiEvent::DownloadState { op: id, done },
                            );
                            if done {
                                forget(id);
                            }
                        }
                        Ok(())
                    })),
                    &mut state_token,
                )?;
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
