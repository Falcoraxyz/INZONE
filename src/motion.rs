//! Interface motion in one place: short, decelerating transitions, and none
//! when Windows is set to show fewer animations.
//!
//! The rule from the design side: animate things seen occasionally (panes,
//! panels, strips, toasts), never things used a hundred times a day (typing,
//! tab switching) unless the motion explains where something went.

use std::sync::OnceLock;

use eframe::egui::{self, Context, Id};

/// A small thing: a menu, a fade.
pub const FAST: f32 = 0.12;
/// A strip, a drawer.
pub const BASE: f32 = 0.16;
/// A whole panel.
pub const SLOW: f32 = 0.22;

/// Whether Windows asks for fewer animations (Settings › Accessibility ›
/// Visual effects › Animation effects).
pub fn reduced() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let mut animations = 1i32;
        // Safety: a pointer to a local i32, written by the system call.
        unsafe { SystemParametersInfoW(0x1042, 0, &mut animations, 0) };
        animations == 0
    })
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, flags: u32) -> i32;
}

/// Eased 0..1 for a boolean state, animated unless motion is off. egui asks
/// for repaints while the value is still moving.
pub fn eased(
    ctx: &Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    seconds: f32,
) -> f32 {
    if reduced() {
        return if on { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(
        Id::unique(id),
        on,
        seconds,
        egui::emath::easing::exponential_out,
    )
}

/// The opacity of a toast: it fades in, holds, and fades out before it goes.
/// `age` and `left` are seconds since it appeared and until it ends.
pub fn toast_alpha(age: f32, left: f32) -> f32 {
    if reduced() {
        return 1.0;
    }
    (age / 0.12).clamp(0.0, 1.0).min(left / 0.20).clamp(0.0, 1.0)
}

/// Move `current` toward `target` for a frame of `dt`, fast enough to feel
/// direct and slow enough to read as motion. Returns the new value and
/// whether it is still moving.
pub fn approach(current: egui::Rect, target: egui::Rect, dt: f32) -> (egui::Rect, bool) {
    if reduced() {
        return (target, false);
    }
    let k = 1.0 - (-dt / 0.055).exp();
    let lerp = |a: f32, b: f32| a + (b - a) * k;
    let next = egui::Rect::from_min_max(
        egui::pos2(lerp(current.min.x, target.min.x), lerp(current.min.y, target.min.y)),
        egui::pos2(lerp(current.max.x, target.max.x), lerp(current.max.y, target.max.y)),
    );
    let settled = (next.min - target.min).length() < 0.5 && (next.max - target.max).length() < 0.5;
    (if settled { target } else { next }, !settled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_fades_in_and_out() {
        assert_eq!(toast_alpha(0.0, 4.0), 0.0);
        assert!(toast_alpha(0.06, 4.0) > 0.0 && toast_alpha(0.06, 4.0) < 1.0);
        assert_eq!(toast_alpha(0.5, 3.0), 1.0);
        assert!(toast_alpha(3.0, 0.10) < 1.0);
        assert_eq!(toast_alpha(3.0, 0.0), 0.0);
    }

    #[test]
    fn a_rect_settles_on_its_target() {
        let from = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 100.0));
        let to = egui::Rect::from_min_max(egui::pos2(50.0, 0.0), egui::pos2(150.0, 100.0));
        let (once, moving) = approach(from, to, 0.016);
        assert!(moving, "one frame is not enough at 60 fps");
        assert!(once.min.x > from.min.x && once.min.x < to.min.x);
        // After a second of frames it is exactly there.
        let mut now = from;
        for _ in 0..120 {
            let (next, _) = approach(now, to, 0.016);
            now = next;
        }
        assert_eq!(now, to);
    }
}
