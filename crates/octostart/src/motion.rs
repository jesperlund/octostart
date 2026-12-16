//! Motion design: short, interruptible animations that never hold up input.
//!
//! Opening never waits on animation: the glass panel appears immediately and
//! its content flows in over it. All durations stay under ~200 ms.

use std::sync::OnceLock;
use std::time::Duration;

use gpui::{
    Animation, AnimationElement, AnimationExt as _, ElementId, IntoElement, SpringConfig, Styled,
    px,
};

/// How long one element takes to reveal itself.
pub const REVEAL: Duration = Duration::from_millis(170);
/// Gap between consecutive list rows in a staggered reveal.
pub const STAGGER: Duration = Duration::from_millis(14);
/// Only the first rows are staggered; later ones (usually off-screen) share the last delay.
pub const MAX_STAGGERED_ROWS: usize = 10;
/// Fade-and-drop when closing with Esc or the Win key.
const CLOSE: Duration = Duration::from_millis(110);
/// Time for the blank, cloaked frame to reach the screen before the window is hidden.
pub const HIDE_SETTLE: Duration = Duration::from_millis(50);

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

/// Quartic ease-out: fast start, soft landing.
fn ease_out_quart(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

/// Fades `element` in while sliding it up by `distance` pixels, starting after `delay`.
///
/// `element` must be `relative()` positioned for the slide to apply.
pub fn reveal<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    delay: Duration,
    distance: f32,
) -> AnimationElement<E> {
    reveal_with(element, id, delay, REVEAL, distance)
}

pub fn reveal_with<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    delay: Duration,
    duration: Duration,
    distance: f32,
) -> AnimationElement<E> {
    let (delay, duration) = (scaled(delay), scaled(duration));
    let total = delay + duration;
    let start = delay.as_secs_f32() / total.as_secs_f32();
    element.with_animation(
        id,
        Animation::new(total)
            .with_easing(move |t| ease_out_quart(((t - start) / (1. - start)).clamp(0., 1.))),
        move |element, progress| {
            element
                .opacity(progress)
                .top(px((1. - progress) * distance))
        },
    )
}

/// Fades `element` out while letting it drop by `distance` pixels.
pub fn dismiss<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<ElementId>,
    distance: f32,
) -> AnimationElement<E> {
    element.with_animation(
        id,
        Animation::new(close_duration()).with_easing(|t| t * t),
        move |element, progress| element.opacity(1. - progress).top(px(progress * distance)),
    )
}

/// Delay for row `index` in a staggered list reveal.
pub fn row_delay(base: Duration, index: usize) -> Duration {
    base + STAGGER * index.min(MAX_STAGGERED_ROWS) as u32
}
