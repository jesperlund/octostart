//! The Kickoff-style panel: search on top, categories on the left, results on
//! the right, user and power in the footer.
//!
//! Spike scope: entries are a fixed list of built-in Windows apps. The real
//! app index, fuzzy ranking and file search come in later milestones.

use std::time::{Duration, Instant};

use gpui::{
    AnimationExt as _, AnyElement, ClickEvent, Context, FocusHandle, Hsla, KeyDownEvent,
    MouseMoveEvent, Rgba, SharedString, SpringAnimation, Window, div, prelude::*, px, rgb, rgba,
};

use crate::motion;
use crate::platform::{self, Backdrop, PanelWindow};

/// Fixed row metrics, so highlights can be positioned without measuring.
const ROW_HEIGHT: f32 = 48.;
const ROW_GAP: f32 = 2.;
const CATEGORY_HEIGHT: f32 = 34.;
const CATEGORY_GAP: f32 = 2.;

/// Ignore a toggle that arrives this soon after a blur-hide. Clicking the tray
/// icon while the panel is open first blurs it (hiding it) and then sends a
/// toggle, which would otherwise immediately reopen it.
const REOPEN_DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Favorites,
    All,
    System,
    Accessories,
    Internet,
    Development,
}

impl Category {
    const SIDEBAR: [Category; 6] = [
        Self::Favorites,
        Self::All,
        Self::System,
        Self::Accessories,
        Self::Internet,
        Self::Development,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Favorites => "Favorites",
            Self::All => "All apps",
            Self::System => "System",
            Self::Accessories => "Accessories",
            Self::Internet => "Internet",
            Self::Development => "Development",
        }
    }
}

struct Entry {
    name: &'static str,
    description: &'static str,
    category: Category,
    favorite: bool,
    /// Passed to `start`: an executable on PATH / App Paths, or a URI.
    target: &'static str,
    color: u32,
}

const fn entry(
    name: &'static str,
    description: &'static str,
    category: Category,
    favorite: bool,
    target: &'static str,
    color: u32,
) -> Entry {
    Entry {
        name,
        description,
        category,
        favorite,
        target,
        color,
    }
}

const ENTRIES: &[Entry] = &[
    entry(
        "Terminal",
        "Windows Terminal",
        Category::Development,
        true,
        "wt",
        0x4b5563,
    ),
    entry(
        "File Explorer",
        "Browse files",
        Category::System,
        true,
        "explorer",
        0xeab308,
    ),
    entry(
        "Microsoft Edge",
        "Web browser",
        Category::Internet,
        true,
        "msedge",
        0x0ea5e9,
    ),
    entry(
        "Settings",
        "Windows settings",
        Category::System,
        true,
        "ms-settings:",
        0x6b7280,
    ),
    entry(
        "Notepad",
        "Plain text editor",
        Category::Accessories,
        true,
        "notepad",
        0x3b82f6,
    ),
    entry(
        "Calculator",
        "Calculator",
        Category::Accessories,
        false,
        "calc",
        0x64748b,
    ),
    entry(
        "Paint",
        "Draw and edit images",
        Category::Accessories,
        false,
        "mspaint",
        0xec4899,
    ),
    entry(
        "Snipping Tool",
        "Screenshots",
        Category::Accessories,
        false,
        "ms-screenclip:",
        0xa855f7,
    ),
    entry(
        "Task Manager",
        "Processes and performance",
        Category::System,
        false,
        "taskmgr",
        0x22c55e,
    ),
    entry(
        "Control Panel",
        "Classic settings",
        Category::System,
        false,
        "control",
        0x2563eb,
    ),
    entry(
        "Command Prompt",
        "cmd.exe",
        Category::Development,
        false,
        "cmd",
        0x1f2937,
    ),
    entry(
        "PowerShell",
        "Windows PowerShell",
        Category::Development,
        false,
        "powershell",
        0x1d4ed8,
    ),
    entry(
        "Registry Editor",
        "regedit",
        Category::Development,
        false,
        "regedit",
        0x0891b2,
    ),
];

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
    /// Not on screen; renders an empty panel so that is what the next show reveals.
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
    /// remounts the content and replays its entrance animations.
    generation: u64,
    /// Bumped when the list is replaced (open, category switch) to replay the row stagger.
    list_epoch: u64,
    /// Delay before the first row appears in the current list reveal.
    list_delay: Duration,
    query: String,
    category: Category,
    selected: usize,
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

        if platform::RESIDENT {
            // Create the swapchain and draw a first (blank) frame now, invisibly,
            // instead of on the first Win key press.
            panel.prewarm();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                this.update(cx, |this, _| {
                    if this.phase == Phase::Hidden && this.generation == 0 {
                        this.panel.hide();
                    }
                })
                .ok();
            })
            .detach();
        }

        Self {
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
            list_delay: Duration::from_millis(40),
            query: String::new(),
            category: Category::Favorites,
            selected: 0,
            render_requested_at: None,
            show_latency: None,
            blur_hidden_at: None,
            user_name: platform::user_name().into(),
        }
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
        self.generation += 1;
        self.list_epoch += 1;
        self.list_delay = Duration::from_millis(40);
        let wake = at.elapsed();
        let steps = self.panel.show();
        // The panel is on screen now (showing the blank frame left when it was
        // hidden); content follows on the next frame.
        let latency = ShowLatency {
            total: at.elapsed(),
            wake,
            steps,
        };
        log::info!("hotkey -> visible: {latency}");
        self.show_latency = Some(latency);
        self.render_requested_at = Some(at);
        window.focus(&self.focus_handle, cx);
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

    /// Immediate close (launch, click outside). The window is cloaked at once,
    /// renders a blank frame while invisible, and is hidden shortly after, so
    /// the next open never flashes the old content.
    fn hide_now(&mut self, cx: &mut Context<Self>) {
        if !platform::RESIDENT {
            return;
        }
        self.phase = Phase::Hidden;
        self.panel.cloak();
        self.reset();
        cx.notify();
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::HIDE_SETTLE).await;
            this.update(cx, |this, _| {
                if this.phase == Phase::Hidden && this.generation == generation {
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
    }

    fn set_category(&mut self, category: Category) {
        if category != self.category || !self.query.is_empty() {
            self.list_epoch += 1;
            self.list_delay = Duration::ZERO;
        }
        self.category = category;
        self.query.clear();
        self.selected = 0;
    }

    fn results(&self) -> Vec<&'static Entry> {
        let query = self.query.trim().to_lowercase();
        if !query.is_empty() {
            // Placeholder matching; nucleo fuzzy matching + frecency come later.
            return ENTRIES
                .iter()
                .filter(|e| {
                    e.name.to_lowercase().contains(&query)
                        || e.description.to_lowercase().contains(&query)
                })
                .collect();
        }
        let mut entries: Vec<_> = ENTRIES
            .iter()
            .filter(|e| match self.category {
                Category::Favorites => e.favorite,
                Category::All => true,
                other => e.category == other,
            })
            .collect();
        if self.category != Category::Favorites {
            entries.sort_by_key(|e| e.name);
        }
        entries
    }

    fn launch(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        log::info!("launching {}", entry.name);
        platform::launch(entry.target);
        self.hide_now(cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.phase != Phase::Open {
            return;
        }
        let keystroke = &event.keystroke;
        let mods = keystroke.modifiers;
        let count = self.results().len();
        match keystroke.key.as_str() {
            "escape" => {
                if self.query.is_empty() {
                    self.close(cx);
                } else {
                    self.query.clear();
                    self.selected = 0;
                }
            }
            "enter" => {
                if let Some(entry) = self.results().get(self.selected).copied() {
                    self.launch(entry, cx);
                }
            }
            "up" if count > 0 => self.selected = (self.selected + count - 1) % count,
            "down" if count > 0 => self.selected = (self.selected + 1) % count,
            "tab" => {
                let sidebar = &Category::SIDEBAR;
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
                self.selected = 0;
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
                        self.selected = 0;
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.render_requested_at.take() {
            log::info!(
                "hotkey -> first content render: {:.2} ms",
                at.elapsed().as_secs_f64() * 1000.
            );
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

        match self.phase {
            Phase::Hidden => root,
            Phase::Open => root.child(self.render_content(&palette, cx)),
            Phase::Closing => root.child(motion::dismiss(
                self.render_content(&palette, cx),
                ("closing", self.generation),
                10.,
            )),
        }
    }
}

impl Launcher {
    fn render_content(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let results = self.results();
        div()
            .id(("panel", self.generation))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(motion::reveal(
                self.render_search(palette),
                "search",
                Duration::ZERO,
                10.,
            ))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(motion::reveal(
                        self.render_sidebar(palette, cx),
                        "sidebar",
                        Duration::from_millis(30),
                        10.,
                    ))
                    .child(self.render_results(&results, palette, cx)),
            )
            .child(motion::reveal(
                self.render_footer(palette, cx),
                "footer",
                Duration::from_millis(60),
                6.,
            ))
    }

    fn render_search(&self, palette: &Palette) -> gpui::Div {
        let (text, color) = if self.query.is_empty() {
            (
                "Type to search apps, files and settings".into(),
                palette.muted,
            )
        } else {
            (SharedString::from(self.query.clone()), palette.text)
        };
        div().relative().p_3().child(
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

    fn render_sidebar(&self, palette: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let searching = !self.query.is_empty();
        let active_ix = Category::SIDEBAR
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
            .children(Category::SIDEBAR.into_iter().map(|category| {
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
            .relative()
            .w(px(168.))
            .p_2()
            .bg(palette.sidebar)
            .child(items)
    }

    fn render_results(
        &self,
        results: &[&'static Entry],
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let heading = if self.query.is_empty() {
            self.category.label().to_string()
        } else {
            format!("Results for “{}”", self.query)
        };
        let base = self.list_delay;

        let rows = div()
            .id(("list", self.list_epoch))
            .relative()
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .when(!results.is_empty(), |d| {
                d.child(self.render_selection(palette, base))
            })
            .children(results.iter().enumerate().map(|(ix, entry)| {
                let entry: &'static Entry = entry;
                let row = div()
                    .id(ix)
                    .relative()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(ROW_HEIGHT))
                    .px_3()
                    .rounded_md()
                    .child(app_tile(entry))
                    .child(
                        div().flex().flex_col().child(entry.name).child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .child(entry.description),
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
                        this.launch(entry, cx);
                    }));
                motion::reveal(row, ("row", ix), motion::row_delay(base, ix), 12.)
            }));

        div()
            .id("results")
            .flex()
            .flex_col()
            .flex_1()
            .gap_1()
            .p_2()
            .overflow_y_scroll()
            .child(motion::reveal(
                div()
                    .relative()
                    .px_3()
                    .text_xs()
                    .text_color(palette.muted)
                    .child(heading),
                ("heading", self.list_epoch),
                base,
                6.,
            ))
            .when(results.is_empty(), |d| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_color(palette.muted)
                        .child("No matches"),
                )
            })
            .child(rows)
    }

    /// The selected-row highlight: one element that glides between rows on a
    /// spring, faded in together with the first row.
    fn render_selection(&self, palette: &Palette, base: Duration) -> AnyElement {
        let top = self.selected as f32 * (ROW_HEIGHT + ROW_GAP);
        let highlight = div()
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
            );
        motion::reveal(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .child(highlight),
            "selection-reveal",
            base,
            0.,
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
            None => format!("{} backdrop (F2)", self.backdrop.label()),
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

        div()
            .relative()
            .flex()
            .flex_col()
            .child(status_strip)
            .child(footer)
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
                    platform::launch("rundll32.exe user32.dll,LockWorkStation");
                    this.hide_now(cx);
                }))
        })
        .child(label)
}

/// Colored letter tile standing in for the real app icon.
fn app_tile(entry: &Entry) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded_md()
        .bg(rgb(entry.color))
        .text_color(rgb(0xffffff))
        .child(entry.name[..1].to_string())
}

fn search_glyph(color: Hsla) -> impl IntoElement {
    // A drawn magnifier, so the spike doesn't depend on an icon font.
    div()
        .relative()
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
