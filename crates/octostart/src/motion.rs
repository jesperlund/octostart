//! Motion design: short, interruptible animations that never hold up input.
//!
//! What makes motion look smooth here, learned the hard way:
//!
//! - **Few moving parts.** The whole panel content opens and closes as one
//!   layer. Rows only fade in (staggered); they do not slide on open, so dozens
//!   of independently moving text runs cannot jitter against each other.
//! - **Whole device pixels.** GPUI snaps glyphs vertically to device pixels,
//!   but not boxes. A slide by fractional pixels therefore moves text and
//!   backgrounds by different amounts from frame to frame, which reads as
//!   judder. Every slide offset is rounded to the device pixel grid.
//! - **A hidden first frame.** The first frame or two after the window is
//!   shown are the least regular (DWM composes the newly visible window,
//!   activation messages arrive). The open animation holds at zero opacity for
//!   [`HOLD`] so any hiccup there is invisible.
//! - **Easing that lands softly** (cubic ease-out), over ~200 ms.

use std::sync::OnceLock;
use std::time::Duration;

use gpui::{
    Animation, AnimationElement, AnimationExt as _, ElementId, IntoElement, SpringConfig, Styled,
    px,
};

/// Opacity stays at zero this long after the window appears (see module docs).
const HOLD: Duration = Duration::from_millis(16);
/// The panel content fading and sliding in.
const OPEN: Duration = Duration::from_millis(210);
/// How far the panel content rises while opening, in logical pixels.
const OPEN_RISE: f32 = 14.;
/// Fade-and-drop when closing with Esc or the Win key.
const CLOSE: Duration = Duration::from_millis(120);
const CLOSE_DROP: f32 = 8.;
/// One row fading in, and the gap between consecutive rows.
const ROW: Duration = Duration::from_millis(150);
const STAGGER: Duration = Duration::from_millis(12);
/// Only the first rows are staggered; later ones share the last delay.
const MAX_STAGGERED_ROWS: usize = 12;
/// How far rows rise when the list is replaced (category switch).
const SWAP_RISE: f32 = 6.;

/// Highlights (selection, active category) glide on a slightly underdamped
/// spring: settles in about 150 ms with a barely visible overshoot.
const HIGHLIGHT_SPRING: SpringConfig = SpringConfig::new(700., 50., 1.);

/// Debug aid for tuning motion: `OCTOSTART_SLOWMO=10` plays every animation
/// ten times slower.
fn slowmo() -> f32 {
    static FACTOR: OnceLock<f32> = OnceLock::new();
    *FACTOR.get_or_init(|| {
        std::env::var("OCTOSTART_SLOWMO")
            .ok()
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|factor| *factor >= 1.)
            .unwrap_or(1.)
    })
}

fn scaled(duration: Duration) -> Duration {
    duration.mul_f32(slowmo())
}

pub fn close_duration() -> Duration {
    scaled(CLOSE)
}

pub fn highlight_spring() -> SpringConfig {
    // Slowing a spring by k in time: stiffness / k², damping / k.
    let k = slowmo();
    SpringConfig::new(
        HIGHLIGHT_SPRING.stiffness / (k * k),
        HIGHLIGHT_SPRING.damping / k,
        HIGHLIGHT_SPRING.mass,
    )
}

fn ease_out_cubic(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

fn ease_in_quad(t: f32) -> f32 {
    t * t
}

/// Rounds a logical offset to whole device pixels.
fn snap(offset: f32, scale: f32) -> f32 {
    (offset * scale).round() / scale
}

/// Plays `easing` over `duration` after `delay`, as one GPUI animation.
fn delayed(delay: Duration, duration: Duration, easing: fn(f32) -> f32) -> Animation {
    let (delay, duration) = (scaled(delay), scaled(duration));
    let total = delay + duration;
    let start = delay.as_secs_f32() / total.as_secs_f32();
    Animation::new(total).with_easing(move |t| easing(((t - start) / (1. - start)).clamp(0., 1.)))
}

/// The panel content opening: fades in while rising into place.
/// `element` must be `relative()` positioned.
pub fn open<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    scale: f32,
) -> AnimationElement<E> {
    element.with_animation(
        id,
        delayed(HOLD, OPEN, ease_out_cubic),
        move |element, progress| {
            element
                .opacity(progress)
                .top(px(snap((1. - progress) * OPEN_RISE, scale)))
        },
    )
}

/// The panel content closing: fades out while dropping slightly.
pub fn close<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    scale: f32,
) -> AnimationElement<E> {
    element.with_animation(
        id,
        Animation::new(close_duration()).with_easing(ease_in_quad),
        move |element, progress| {
            element
                .opacity(1. - progress)
                .top(px(snap(progress * CLOSE_DROP, scale)))
        },
    )
}

/// Row `index` of a list appearing. On open (`rise == false`) rows only fade,
/// riding on the panel's own movement; when the list is swapped they also
/// rise a little. `element` must be `relative()` positioned.
pub fn row<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    index: usize,
    rise: bool,
    scale: f32,
) -> AnimationElement<E> {
    let base = if rise {
        Duration::ZERO
    } else {
        HOLD + STAGGER * 2
    };
    let delay = base + STAGGER * index.min(MAX_STAGGERED_ROWS) as u32;
    let distance = if rise { SWAP_RISE } else { 0. };
    element.with_animation(
        id,
        delayed(delay, ROW, ease_out_cubic),
        move |element, progress| {
            element
                .opacity(progress)
                .top(px(snap((1. - progress) * distance, scale)))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_land_on_device_pixels() {
        assert_eq!(snap(3.3, 1.), 3.);
        assert!((snap(3.3, 1.5) * 1.5 - 5.).abs() < 1e-5);
        assert_eq!(snap(0.2, 2.), 0.);
    }
}
