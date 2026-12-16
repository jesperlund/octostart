//! The Kickoff-style panel: search on top, categories on the left, results on
//! the right, user and power in the footer.
//!
//! Apps come from the platform's app index (Start Menu shortcuts and Store
//! apps on Windows), are matched with nucleo and ranked by launch history.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{
    AnimationExt as _, AnyElement, ClickEvent, Context, FocusHandle, FontWeight, HighlightStyle,
    Hsla, ImageSource, KeyDownEvent, MouseMoveEvent, RenderImage, Rgba, ScrollHandle, SharedString,
    SpringAnimation, StyledText, Window, div, img, prelude::*, px, rgb, rgba,
};
use octostart_core::{App, Category, History, Hit, Kind, Searcher, highlight_ranges, unix_now};

use crate::motion;
use crate::platform::{self, Backdrop, IndexEvent, Indexer, PanelWindow};

/// Fixed row metrics, so highlights can be positioned without measuring.
const ROW_HEIGHT: f32 = 48.;
const ROW_GAP: f32 = 2.;
const CATEGORY_HEIGHT: f32 = 32.;
const CATEGORY_GAP: f32 = 2.;
const ICON_SIZE: f32 = 32.;
/// Rows after this many appear without an entrance animation (they start off-screen).
const ANIMATED_ROWS: usize = 16;

/// Search results beyond this many are noise; category lists show everything.
const MAX_SEARCH_RESULTS: usize = 50;

/// Ignore a toggle that arrives this soon after a blur-hide. Clicking the tray
/// icon while the panel is open first blurs it (hiding it) and then sends a
/// toggle, which would otherwise immediately reopen it.
const REOPEN_DEBOUNCE: Duration = Duration::from_millis(300);
/// Opening the panel rescans the apps in the background if the last scan is older.
const RESCAN_AFTER: Duration = Duration::from_secs(60);
/// If the frame that hides the content never comes, hide the window anyway.
const HIDE_FALLBACK: Duration = Duration::from_millis(250);
/// After the index changes, draw once off-screen this much later (see `schedule_prewarm`).
const PREWARM_DELAY: Duration = Duration::from_millis(400);
const PREWARM_FRAMES: Duration = Duration::from_millis(250);

/// Hotkey-to-visible time, split up so slow steps can be spotted on real hardware.
#[derive(Clone, Copy)]
struct ShowLatency {
    total: Duration,
    /// From the key press until the UI thread handles it.
    wake: Duration,
    steps: platform::ShowTimings,
}

impl std::fmt::Display for ShowLatency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        write!(
            f,
            "shown in {:.1} ms (wake {:.1}, place {:.1}, show {:.1}, focus {:.1})",
            ms(self.total),
            ms(self.wake),
            ms(self.steps.place),
            ms(self.steps.show),
            ms(self.steps.focus),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Not on screen. Still renders the (reset) content, fully transparent, so
    /// the last frame drawn before hiding is empty glass and text layouts stay
    /// cached for the next open.
    Hidden,
    Open,
    /// Playing the close animation; hidden when it ends.
    Closing,
}

pub struct Launcher {
    focus_handle: FocusHandle,
    panel: PanelWindow,
    backdrop: Backdrop,
    phase: Phase,
    /// Bumped on every open; part of the content's element id, so each open
    /// remounts the content and replays its entrance animation.
    generation: u64,
    /// Bumped when the list is replaced by a category switch, to replay the rows' entrance.
    list_epoch: u64,
    /// Whether the current list entered by a category switch (rows rise) or with the panel.
    list_swapped: bool,
    /// Set when the content was emptied for hiding: the next drawn frame hides the window.
    hide_after_frame: bool,
    prewarm_token: u64,
    /// Device pixels per logical pixel, for snapping animation offsets.
    scale: f32,

    query: String,
    category: Category,
    selected: usize,
    hits: Vec<Hit>,
    scroll: ScrollHandle,

    apps: Vec<App>,
    icons: HashMap<String, Arc<RenderImage>>,
    /// The Settings app's id: its icon is shown for Settings pages.
    settings_app: Option<String>,
    indexer: Indexer,
    last_scan: Instant,
    searcher: Searcher,
    history: History,
    history_path: Option<PathBuf>,

    /// Set when a toggle shows the panel; consumed by the next render.
    render_requested_at: Option<Instant>,
    show_latency: Option<ShowLatency>,
    blur_hidden_at: Option<Instant>,
    user_name: SharedString,
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let panel = PanelWindow::new(window);
        let backdrop = if platform::RESIDENT {
            Backdrop::Acrylic
        } else {
            Backdrop::Solid
        };
        panel.set_backdrop(window, backdrop);
        window.focus(&focus_handle, cx);

        // Dismiss on blur, like the native Start menu.
        cx.observe_window_activation(window, |this, window, cx| {
            if this.phase != Phase::Hidden && !window.is_window_active() {
                this.hide_now(cx);
                this.blur_hidden_at = Some(Instant::now());
            }
        })
        .detach();

        let scale = window.scale_factor();
        let (tx, mut index_events) = futures::channel::mpsc::unbounded();
        let indexer = platform::start_indexer((ICON_SIZE * scale).round() as u32, tx);
        cx.spawn(async move |this, cx| {
            while let Some(event) = index_events.next().await {
                if this
                    .update(cx, |this, cx| this.apply_index_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let history_path = platform::data_dir().map(|dir| dir.join("history.json"));
        let history = history_path
            .as_deref()
            .map(History::load)
            .unwrap_or_default();

        let mut this = Self {
            focus_handle,
            panel,
            backdrop,
            phase: if platform::RESIDENT {
                Phase::Hidden
            } else {
                Phase::Open
            },
            generation: 0,
            list_epoch: 0,
            list_swapped: false,
            hide_after_frame: false,
            prewarm_token: 0,
            scale,
            query: String::new(),
            category: Category::Favorites,
            selected: 0,
            hits: Vec::new(),
            scroll: ScrollHandle::new(),
            apps: Vec::new(),
            icons: HashMap::new(),
            settings_app: None,
            indexer,
            last_scan: Instant::now(),
            searcher: Searcher::default(),
            history,
            history_path,
            render_requested_at: None,
            show_latency: None,
            blur_hidden_at: None,
            user_name: platform::user_name().into(),
        };
        this.schedule_prewarm(Duration::ZERO, cx);
        this
    }

    fn apply_index_event(&mut self, event: IndexEvent, cx: &mut Context<Self>) {
        match event {
            IndexEvent::Apps(apps) => {
                let selected_id = self.selected_app().map(|app| app.id.clone());
                self.apps = apps;
                self.settings_app = self
                    .apps
                    .iter()
                    .find(|app| app.kind == Kind::App && app.name.eq_ignore_ascii_case("settings"))
                    .map(|app| app.id.clone());
                self.refresh();
                // Keep the selection on the same app if it is still listed.
                if let Some(ix) = selected_id
                    .and_then(|id| self.hits.iter().position(|hit| self.apps[hit.app].id == id))
                {
                    self.selected = ix;
                }
            }
            IndexEvent::Icons(icons) => self.icons.extend(icons),
        }
        cx.notify();
        self.schedule_prewarm(PREWARM_DELAY, cx);
    }

    /// While hidden, draws a few frames off-screen so the next open finds
    /// text shaped and icons uploaded instead of doing it in its first frame.
    fn schedule_prewarm(&mut self, delay: Duration, cx: &mut Context<Self>) {
        if !platform::RESIDENT || self.phase != Phase::Hidden {
            return;
        }
        self.prewarm_token += 1;
        let (token, generation) = (self.prewarm_token, self.generation);
        let still_hidden = move |this: &Self| {
            this.phase == Phase::Hidden
                && this.generation == generation
                && this.prewarm_token == token
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let started = this
                .update(cx, |this, cx| {
                    let ok = still_hidden(this);
                    if ok {
                        this.panel.prewarm();
                        cx.notify();
                    }
                    ok
                })
                .unwrap_or(false);
            if !started {
                return;
            }
            cx.background_executor().timer(PREWARM_FRAMES).await;
            this.update(cx, |this, _| {
                if still_hidden(this) {
                    this.panel.hide();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn toggle(&mut self, at: Instant, window: &mut Window, cx: &mut Context<Self>) {
        match self.phase {
            Phase::Open => self.close(cx),
            // Pressed again mid-close: come straight back.
            Phase::Closing => self.open(at, window, cx),
            Phase::Hidden => {
                let just_blurred = self
                    .blur_hidden_at
                    .is_some_and(|hidden| hidden.elapsed() < REOPEN_DEBOUNCE);
                if !just_blurred {
                    self.open(at, window, cx);
                }
            }
        }
    }

    fn open(&mut self, at: Instant, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        self.phase = Phase::Open;
        self.hide_after_frame = false;
        self.generation += 1;
        self.list_swapped = false;
        let wake = at.elapsed();
        // The window shows the empty frame drawn before it was hidden; the
        // content fades in over it from the next frame on.
        let steps = self.panel.show();
        let latency = ShowLatency {
            total: at.elapsed(),
            wake,
            steps,
        };
        log::info!("hotkey -> visible: {latency}");
        self.show_latency = Some(latency);
        self.render_requested_at = Some(at);
        window.focus(&self.focus_handle, cx);
        if self.last_scan.elapsed() > RESCAN_AFTER {
            self.last_scan = Instant::now();
            self.indexer.rescan();
        }
        cx.notify();
    }

    /// Animated close (Esc, Win key).
    fn close(&mut self, cx: &mut Context<Self>) {
        if !platform::RESIDENT || self.phase != Phase::Open {
            return;
        }
        if cx.reduce_motion() {
            self.hide_now(cx);
            return;
        }
        self.phase = Phase::Closing;
        cx.notify();
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(motion::close_duration())
                .await;
            this.update(cx, |this, cx| {
                if this.phase == Phase::Closing && this.generation == generation {
                    this.hide_now(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Immediate close (launch, click outside, end of the close animation).
    ///
    /// The content goes transparent first; the window is hidden only once
    /// that empty frame has been drawn (see `render`), so the swapchain never
    /// keeps stale content for the next open to flash.
    fn hide_now(&mut self, cx: &mut Context<Self>) {
        if !platform::RESIDENT {
            return;
        }
        self.phase = Phase::Hidden;
        self.reset();
        self.hide_after_frame = true;
        cx.notify();
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIDE_FALLBACK).await;
            this.update(cx, |this, _| {
                if this.phase == Phase::Hidden
                    && this.generation == generation
                    && this.hide_after_frame
                {
                    log::warn!("no frame drawn while hiding; hiding anyway");
                    this.hide_after_frame = false;
                    this.panel.hide();
                }
            })
            .ok();
        })
        .detach();
    }

    fn reset(&mut self) {
        self.query.clear();
        self.category = Category::Favorites;
        self.selected = 0;
        self.refresh();
        self.scroll.set_offset(gpui::Point::default());
    }

    /// Recomputes the results for the current query and category.
    fn refresh(&mut self) {
        self.hits = self.searcher.search(
            &self.apps,
            &self.query,
            self.category,
            &self.history,
            unix_now(),
        );
        if !self.query.trim().is_empty() {
            self.hits.truncate(MAX_SEARCH_RESULTS);
        }
        self.selected = self.selected.min(self.hits.len().saturating_sub(1));
    }

    fn query_changed(&mut self) {
        self.selected = 0;
        self.refresh();
        self.scroll.set_offset(gpui::Point::default());
    }

    fn selected_app(&self) -> Option<&App> {
        self.hits.get(self.selected).map(|hit| &self.apps[hit.app])
    }

    /// Favorites and All, then every category that has apps.
    fn sidebar(&self) -> Vec<Category> {
        Category::ALL
            .into_iter()
            .filter(|category| {
                matches!(category, Category::Favorites | Category::All)
                    || self.apps.iter().any(|app| app.category == *category)
            })
            .collect()
    }

    fn set_category(&mut self, category: Category) {
        if category != self.category || !self.query.is_empty() {
            self.list_epoch += 1;
            self.list_swapped = true;
        }
        self.category = category;
        self.query.clear();
        self.query_changed();
    }

    fn select(&mut self, ix: usize) {
        self.selected = ix;
        // Child 0 of the list is the selection highlight.
        self.scroll.scroll_to_item(ix + 1);
    }

    fn launch(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(app) = self.hits.get(ix).map(|hit| self.apps[hit.app].clone()) else {
            return;
        };
        log::info!("launching {} ({})", app.name, app.id);
        platform::launch_app(&app);
        self.history.record(&app.id, unix_now());
        if let Some(path) = self.history_path.clone() {
            let json = self.history.to_json();
            cx.background_spawn(async move {
                if let Err(error) = History::save_json(&json, &path) {
                    log::warn!("cannot save launch history: {error}");
                }
            })
            .detach();
        }
        self.hide_now(cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Open {
            return;
        }
        let keystroke = &event.keystroke;
        let mods = keystroke.modifiers;
        let count = self.hits.len();
        match keystroke.key.as_str() {
            "escape" => {
                if self.query.is_empty() {
                    self.close(cx);
                } else {
                    self.query.clear();
                    self.query_changed();
                }
            }
            "enter" => self.launch(self.selected, cx),
            "up" if count > 0 => self.select((self.selected + count - 1) % count),
            "down" if count > 0 => self.select((self.selected + 1) % count),
            "home" if count > 0 => self.select(0),
            "end" if count > 0 => self.select(count - 1),
            "pageup" if count > 0 => self.select(self.selected.saturating_sub(8)),
            "pagedown" if count > 0 => self.select((self.selected + 8).min(count - 1)),
            "tab" => {
                let sidebar = self.sidebar();
                let ix = sidebar
                    .iter()
                    .position(|c| *c == self.category)
                    .unwrap_or(0);
                let step = if mods.shift { sidebar.len() - 1 } else { 1 };
                self.set_category(sidebar[(ix + step) % sidebar.len()]);
            }
            "backspace" => {
                if mods.control {
                    delete_last_word(&mut self.query);
                } else {
                    self.query.pop();
                }
                self.query_changed();
            }
            // Spike-only: cycle the backdrop to compare materials on real hardware.
            "f2" => {
                self.backdrop = self.backdrop.next();
                self.panel.set_backdrop(window, self.backdrop);
            }
            _ => {
                let typed = keystroke.key_char.as_deref().filter(|text| {
                    !mods.control
                        && !mods.alt
                        && !mods.platform
                        && !text.chars().any(char::is_control)
                });
                match typed {
                    Some(text) => {
                        self.query.push_str(text);
                        self.query_changed();
                    }
                    None => return,
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

/// Colors for the spike; real themes (TOML palettes + a "system" theme) come later.
struct Palette {
    background: Rgba,
    sidebar: Rgba,
    field: Rgba,
    border: Rgba,
    hover: Rgba,
    selected: Rgba,
    text: Hsla,
    muted: Hsla,
    accent: Rgba,
}

impl Palette {
    fn new(backdrop: Backdrop) -> Self {
        Self {
            background: match backdrop {
                // The acrylic tint is part of the material itself (see panel.rs).
                Backdrop::Acrylic => rgba(0x0c0d1010),
                // Mica is mostly opaque on its own; a light tint evens it out.
                Backdrop::Mica | Backdrop::MicaAlt => rgba(0x14161c40),
                Backdrop::Solid => rgba(0x181a20ff),
            },
            sidebar: rgba(0x00000026),
            field: rgba(0xffffff12),
            border: rgba(0xffffff1f),
            hover: rgba(0xffffff0a),
            selected: rgba(0xffffff1c),
            text: rgb(0xf3f4f6).into(),
            muted: rgb(0x9ca3af).into(),
            accent: rgb(0x60a5fa),
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.render_requested_at.take() {
            log::info!(
                "hotkey -> first content render: {:.2} ms",
                at.elapsed().as_secs_f64() * 1000.
            );
        }
        self.scale = window.scale_factor();

        // This frame is the empty one. Next-frame callbacks run before the
        // next frame is drawn, i.e. after this one has been presented.
        if self.phase == Phase::Hidden && self.hide_after_frame {
            self.hide_after_frame = false;
            let (this, generation) = (cx.entity().downgrade(), self.generation);
            window.on_next_frame(move |_, cx| {
                this.update(cx, |this, _| {
                    if this.phase == Phase::Hidden && this.generation == generation {
                        this.panel.hide();
                    }
                })
                .ok();
            });
        }

        let palette = Palette::new(self.backdrop);
        let root = div()
            .id("launcher")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(palette.background)
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .text_sm();

        let content = self.render_content(&palette, cx);
        let content = match self.phase {
            Phase::Hidden => content.opacity(0.).into_any_element(),
            Phase::Open => {
                motion::open(content, ("open", self.generation), self.scale).into_any_element()
            }
            Phase::Closing => {
                motion::close(content, ("close", self.generation), self.scale).into_any_element()
            }
        };
        root.child(content)
    }
}

impl Launcher {
    fn render_content(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(("panel", self.generation))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_search(palette))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_sidebar(palette, cx))
                    .child(self.render_results(palette, cx)),
            )
            .child(self.render_footer(palette, cx))
    }

    fn render_search(&self, palette: &Palette) -> gpui::Div {
        let (text, color) = if self.query.is_empty() {
            ("Type to search apps and settings".into(), palette.muted)
        } else {
            (SharedString::from(self.query.clone()), palette.text)
        };
        div().p_3().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(40.))
                .px_3()
                .rounded_lg()
                .bg(palette.field)
                .border_1()
                .border_color(palette.border)
                .child(search_glyph(palette.muted))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .text_color(color)
                        .when(self.query.is_empty(), |d| d.child(caret(palette.accent)))
                        .child(text)
                        .when(!self.query.is_empty(), |d| d.child(caret(palette.accent))),
                ),
        )
    }

    fn render_sidebar(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.query.is_empty();
        let sidebar = self.sidebar();
        let active_ix = sidebar
            .iter()
            .position(|c| *c == self.category)
            .unwrap_or(0);

        let items = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(CATEGORY_GAP))
            // Active-category pill, gliding between items on a spring.
            .when(!searching, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .h(px(CATEGORY_HEIGHT))
                        .rounded_md()
                        .bg(palette.selected)
                        .flex()
                        .items_center()
                        .px_3()
                        .child(div().w(px(3.)).h(px(14.)).rounded_full().bg(palette.accent))
                        .with_spring(
                            "category-pill",
                            SpringAnimation::new(motion::highlight_spring())
                                .to(px(active_ix as f32 * (CATEGORY_HEIGHT + CATEGORY_GAP)))
                                .with_epsilon(0.25),
                            |pill, top| pill.top(top),
                        ),
                )
            })
            .children(sidebar.into_iter().map(|category| {
                let active = !searching && category == self.category;
                div()
                    .id(category.label())
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(CATEGORY_HEIGHT))
                    .px_3()
                    .rounded_md()
                    .when(!active, |d| d.text_color(palette.muted))
                    .hover(|s| s.bg(palette.hover))
                    // Spacer where the pill's accent bar sits.
                    .child(div().w(px(3.)))
                    .child(category.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_category(category);
                        cx.notify();
                    }))
            }));

        div()
            .w(px(168.))
            .flex_none()
            .p_2()
            .bg(palette.sidebar)
            .child(items)
    }

    fn render_results(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let heading = if self.query.is_empty() {
            self.category.label().to_string()
        } else {
            format!("Results for “{}”", self.query)
        };
        let rise = self.list_swapped;
        let scale = self.scale;

        let rows = div()
            .id(("list", self.list_epoch))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(ROW_GAP))
                    .when(!self.hits.is_empty(), |d| {
                        d.child(self.render_selection(palette))
                    })
                    .children(self.hits.iter().enumerate().map(|(ix, hit)| {
                        let row = self.render_row(ix, hit, palette, cx);
                        if ix < ANIMATED_ROWS {
                            motion::row(row, ("row", ix), ix, rise, scale).into_any_element()
                        } else {
                            row.into_any_element()
                        }
                    })),
            );

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap_1()
            .p_2()
            .child(
                div()
                    .px_3()
                    .text_xs()
                    .text_color(palette.muted)
                    .child(heading),
            )
            .when(self.hits.is_empty(), |d| {
                let message = if self.apps.is_empty() {
                    "Indexing apps…"
                } else {
                    "No matches"
                };
                d.child(div().px_3().py_2().text_color(palette.muted).child(message))
            })
            .child(rows)
    }

    fn render_row(
        &self,
        ix: usize,
        hit: &Hit,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let app = &self.apps[hit.app];
        let highlights = highlight_ranges(&app.name, &hit.indices)
            .into_iter()
            .map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(palette.accent.into()),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                )
            });
        let name = StyledText::new(app.name.clone()).with_highlights(highlights);
        let detail: SharedString = if app.detail.is_empty() {
            app.category.label().into()
        } else {
            app.detail.clone().into()
        };

        div()
            .id(("app", ix))
            .relative()
            .flex()
            .items_center()
            .gap_3()
            .h(px(ROW_HEIGHT))
            .px_3()
            .rounded_md()
            .child(self.app_icon(app))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(palette.muted)
                            .child(detail),
                    ),
            )
            // Hover moves the selection, so the highlight follows the mouse.
            .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                if this.selected != ix {
                    this.selected = ix;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.launch(ix, cx);
            }))
    }

    /// The app's own icon, or a colored letter tile until (or unless) it loads.
    fn app_icon(&self, app: &App) -> AnyElement {
        let icon_id = match app.kind {
            Kind::App => Some(&app.id),
            Kind::Setting => self.settings_app.as_ref(),
        };
        if let Some(icon) = icon_id.and_then(|id| self.icons.get(id)) {
            return img(ImageSource::Render(icon.clone()))
                .size(px(ICON_SIZE))
                .flex_none()
                .into_any_element();
        }
        let hue = app.id.bytes().fold(0u32, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(byte as u32)
        }) % 360;
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ICON_SIZE))
            .rounded_md()
            .bg(gpui::hsla(hue as f32 / 360., 0.45, 0.42, 1.))
            .text_color(rgb(0xffffff))
            .child(
                app.name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default(),
            )
            .into_any_element()
    }

    /// The selected-row highlight: one element that glides between rows on a spring.
    fn render_selection(&self, palette: &Palette) -> AnyElement {
        let top = self.selected as f32 * (ROW_HEIGHT + ROW_GAP);
        div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(ROW_HEIGHT))
            .rounded_md()
            .bg(palette.selected)
            .with_spring(
                "selection",
                SpringAnimation::new(motion::highlight_spring())
                    .to(px(top))
                    .with_epsilon(0.25),
                |highlight, top| highlight.top(top),
            )
            .into_any_element()
    }

    fn render_footer(&self, palette: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let initial: SharedString = self
            .user_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default()
            .into();
        let status = match self.show_latency {
            Some(latency) => format!("{} (F2) · {latency}", self.backdrop.label()),
            None => format!(
                "{} apps · {} backdrop (F2)",
                self.apps.iter().filter(|app| app.kind == Kind::App).count(),
                self.backdrop.label()
            ),
        };

        let status_strip = div()
            .flex()
            .justify_end()
            .px_4()
            .pb_1()
            .text_xs()
            .text_color(palette.muted)
            .child(status);

        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(56.))
            .px_4()
            .border_t_1()
            .border_color(palette.border)
            .bg(palette.sidebar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(30.))
                            .rounded_full()
                            .bg(palette.accent)
                            .text_color(rgb(0x0b1220))
                            .child(initial),
                    )
                    .child(self.user_name.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(power_button("Lock", true, palette, cx))
                    .child(power_button("Sleep", false, palette, cx))
                    .child(power_button("Restart", false, palette, cx))
                    .child(power_button("Shut down", false, palette, cx)),
            );

        div().flex().flex_col().child(status_strip).child(footer)
    }
}

/// Ctrl+Backspace: removes trailing whitespace, then the word before it,
/// like text fields on Windows.
fn delete_last_word(text: &mut String) {
    let trimmed = text.trim_end().len();
    text.truncate(trimmed);
    let word_start = text
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(ix, c)| ix + c.len_utf8());
    text.truncate(word_start);
}

/// Lock is harmless and wired up; the rest are placeholders in the spike.
fn power_button(
    label: &'static str,
    enabled: bool,
    palette: &Palette,
    cx: &mut Context<Launcher>,
) -> impl IntoElement {
    div()
        .id(label)
        .px_2()
        .py_1()
        .rounded_md()
        .text_xs()
        .when(!enabled, |d| d.text_color(palette.muted).opacity(0.5))
        .when(enabled, |d| {
            d.hover(|s| s.bg(palette.hover))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    platform::run_command("rundll32.exe user32.dll,LockWorkStation");
                    this.hide_now(cx);
                }))
        })
        .child(label)
}

fn search_glyph(color: Hsla) -> impl IntoElement {
    // A drawn magnifier, so the spike doesn't depend on an icon font.
    div()
        .relative()
        .flex_none()
        .size(px(16.))
        .child(
            div()
                .absolute()
                .top(px(1.))
                .left(px(1.))
                .size(px(10.))
                .rounded_full()
                .border_2()
                .border_color(color),
        )
        .child(
            div()
                .absolute()
                .top(px(11.))
                .left(px(10.))
                .w(px(5.))
                .h(px(2.))
                .rounded_full()
                .bg(color),
        )
}

fn caret(color: Rgba) -> impl IntoElement {
    div().w(px(1.5)).h(px(18.)).mx(px(1.)).bg(color)
}

#[cfg(test)]
mod tests {
    use super::delete_last_word;

    #[test]
    fn ctrl_backspace_deletes_whole_words() {
        let cases = [
            ("visual studio", "visual "),
            ("visual ", ""),
            ("visual   ", ""),
            ("one two  ", "one "),
            ("word", ""),
            ("", ""),
            ("café crème", "café "),
        ];
        for (input, expected) in cases {
            let mut text = input.to_string();
            delete_last_word(&mut text);
            assert_eq!(text, expected, "input {input:?}");
        }
    }
}
