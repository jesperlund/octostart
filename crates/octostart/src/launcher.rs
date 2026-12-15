//! The Kickoff-style panel: search on top, categories on the left, results on
//! the right, user and power in the footer.
//!
//! Spike scope: entries are a fixed list of built-in Windows apps. The real
//! app index, fuzzy ranking and file search come in later milestones.

use std::time::{Duration, Instant};

use gpui::{
    ClickEvent, Context, FocusHandle, Hsla, KeyDownEvent, Rgba, SharedString, Window, div,
    prelude::*, px, rgb, rgba,
};

use crate::platform::{self, Backdrop, PanelWindow};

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

pub struct Launcher {
    focus_handle: FocusHandle,
    panel: PanelWindow,
    backdrop: Backdrop,
    visible: bool,
    query: String,
    category: Category,
    selected: usize,
    /// Set when a toggle shows the panel; consumed by the next render.
    show_requested_at: Option<Instant>,
    last_show_latency: Option<Duration>,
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
            if this.visible && !window.is_window_active() {
                this.hide(cx);
                this.blur_hidden_at = Some(Instant::now());
            }
        })
        .detach();

        Self {
            focus_handle,
            panel,
            backdrop,
            visible: !platform::RESIDENT,
            query: String::new(),
            category: Category::Favorites,
            selected: 0,
            show_requested_at: None,
            last_show_latency: None,
            blur_hidden_at: None,
            user_name: platform::user_name().into(),
        }
    }

    pub fn toggle(&mut self, at: Instant, window: &mut Window, cx: &mut Context<Self>) {
        if self.visible {
            self.hide(cx);
            return;
        }
        if self
            .blur_hidden_at
            .is_some_and(|hidden| hidden.elapsed() < REOPEN_DEBOUNCE)
        {
            return;
        }
        self.reset();
        self.show_requested_at = Some(at);
        self.visible = true;
        self.panel.show();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        if !platform::RESIDENT {
            return;
        }
        self.visible = false;
        self.panel.hide();
        // Reset now, so the frame drawn while hidden is already the clean one
        // and reopening never flashes the previous query.
        self.reset();
        cx.notify();
    }

    fn reset(&mut self) {
        self.query.clear();
        self.category = Category::Favorites;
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
        self.hide(cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let mods = keystroke.modifiers;
        let count = self.results().len();
        match keystroke.key.as_str() {
            "escape" => {
                if self.query.is_empty() {
                    self.hide(cx);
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
                self.category = sidebar[(ix + step) % sidebar.len()];
                self.query.clear();
                self.selected = 0;
            }
            "backspace" => {
                self.query.pop();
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
    fn new(translucent: bool) -> Self {
        Self {
            // Over Acrylic/Mica a light tint keeps text readable without hiding the material.
            background: if translucent {
                rgba(0x14161c66)
            } else {
                rgba(0x181a20ff)
            },
            sidebar: rgba(0x00000026),
            field: rgba(0xffffff12),
            border: rgba(0xffffff1f),
            hover: rgba(0xffffff0f),
            selected: rgba(0xffffff1c),
            text: rgb(0xf3f4f6).into(),
            muted: rgb(0x9ca3af).into(),
            accent: rgb(0x60a5fa),
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(at) = self.show_requested_at.take() {
            let latency = at.elapsed();
            log::info!("hotkey -> render: {:.2} ms", latency.as_secs_f64() * 1000.);
            self.last_show_latency = Some(latency);
        }

        let palette = Palette::new(self.backdrop.is_translucent());
        let results = self.results();

        div()
            .id("launcher")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.background)
            .border_1()
            .border_color(palette.border)
            .text_color(palette.text)
            .text_sm()
            .child(self.render_search(&palette))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_sidebar(&palette, cx))
                    .child(self.render_results(&results, &palette, cx)),
            )
            .child(self.render_footer(&palette, cx))
    }
}

impl Launcher {
    fn render_search(&self, palette: &Palette) -> impl IntoElement {
        let (text, color) = if self.query.is_empty() {
            (
                "Type to search apps, files and settings".into(),
                palette.muted,
            )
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
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .w(px(168.))
            .p_2()
            .bg(palette.sidebar)
            .children(Category::SIDEBAR.into_iter().map(|category| {
                let active = !searching && category == self.category;
                div()
                    .id(category.label())
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(px(34.))
                    .px_3()
                    .rounded_md()
                    .when(active, |d| d.bg(palette.selected))
                    .when(!active, |d| d.text_color(palette.muted))
                    .hover(|s| s.bg(palette.hover))
                    .child(
                        div()
                            .w(px(3.))
                            .h(px(14.))
                            .rounded_full()
                            .when(active, |d| d.bg(palette.accent)),
                    )
                    .child(category.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.category = category;
                        this.query.clear();
                        this.selected = 0;
                        cx.notify();
                    }))
            }))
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
        div()
            .id("results")
            .flex()
            .flex_col()
            .flex_1()
            .gap_0p5()
            .p_2()
            .overflow_y_scroll()
            .child(
                div()
                    .px_3()
                    .pb_1()
                    .text_xs()
                    .text_color(palette.muted)
                    .child(heading),
            )
            .when(results.is_empty(), |d| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_color(palette.muted)
                        .child("No matches"),
                )
            })
            .children(results.iter().enumerate().map(|(ix, entry)| {
                let entry: &'static Entry = entry;
                div()
                    .id(ix)
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_1p5()
                    .rounded_md()
                    .when(ix == self.selected, |d| d.bg(palette.selected))
                    .hover(|s| s.bg(palette.hover))
                    .child(app_tile(entry))
                    .child(
                        div().flex().flex_col().child(entry.name).child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .child(entry.description),
                        ),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.launch(entry, cx);
                    }))
            }))
    }

    fn render_footer(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let initial: SharedString = self
            .user_name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default()
            .into();
        let status = match self.last_show_latency {
            Some(latency) => format!(
                "{} (F2) · opened in {:.1} ms",
                self.backdrop.label(),
                latency.as_secs_f64() * 1000.
            ),
            None => format!("{} backdrop (F2)", self.backdrop.label()),
        };

        div()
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
                    .child(
                        div()
                            .mr_2()
                            .text_xs()
                            .text_color(palette.muted)
                            .child(status),
                    )
                    .child(power_button("Lock", true, palette, cx))
                    .child(power_button("Sleep", false, palette, cx))
                    .child(power_button("Restart", false, palette, cx))
                    .child(power_button("Shut down", false, palette, cx)),
            )
    }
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
                    this.hide(cx);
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
