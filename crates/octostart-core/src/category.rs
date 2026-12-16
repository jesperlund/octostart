//! Automatic categories. Windows has no category metadata for apps (unlike
//! freedesktop `.desktop` files), so they are guessed from the app's name and
//! id. Config overrides come later.

/// Sidebar categories. `Favorites` and `All` are views, not app categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Favorites,
    All,
    Internet,
    Office,
    Development,
    Media,
    Games,
    Utilities,
    System,
    /// Pages of the Windows Settings app.
    Settings,
    Other,
}

impl Category {
    /// Sidebar order.
    pub const ALL: [Category; 11] = [
        Self::Favorites,
        Self::All,
        Self::Internet,
        Self::Office,
        Self::Development,
        Self::Media,
        Self::Games,
        Self::Utilities,
        Self::System,
        Self::Settings,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Favorites => "Favorites",
            Self::All => "All apps",
            Self::Internet => "Internet",
            Self::Office => "Office",
            Self::Development => "Development",
            Self::Media => "Media",
            Self::Games => "Games",
            Self::Utilities => "Utilities",
            Self::System => "System",
            Self::Settings => "Settings",
            Self::Other => "Other",
        }
    }

    /// Whether an app in category `app` is listed under this sidebar entry.
    pub fn contains(self, app: Category) -> bool {
        match self {
            // Settings pages are found by searching; they would bury the apps.
            Self::All => app != Self::Settings,
            Self::Favorites => false,
            other => other == app,
        }
    }
}

/// Keywords per category, checked in this order; the first hit wins. A
/// keyword with a space matches as a phrase, otherwise it must equal a whole
/// word of the name, so "code" matches "Visual Studio Code" but not "Codec".
const RULES: &[(Category, &[&str])] = &[
    (
        Category::System,
        &[
            "settings",
            "control panel",
            "task manager",
            "file explorer",
            "registry editor",
            "device manager",
            "disk management",
            "disk cleanup",
            "event viewer",
            "services",
            "system information",
            "system configuration",
            "windows security",
            "windows tools",
            "windows backup",
            "recovery drive",
            "computer management",
            "performance monitor",
            "resource monitor",
            "memory diagnostic",
            "component services",
            "print management",
            "odbc",
            "iscsi",
            "defragment",
            "task scheduler",
            "local security policy",
            "windows update",
            "get help",
            "tips",
        ],
    ),
    (
        Category::Development,
        &[
            "terminal",
            "powershell",
            "command prompt",
            "visual studio",
            "vs code",
            "code",
            "git",
            "github",
            "python",
            "node.js",
            "docker",
            "wsl",
            "ubuntu",
            "debian",
            "kali",
            "sql",
            "jetbrains",
            "intellij",
            "pycharm",
            "webstorm",
            "rider",
            "clion",
            "goland",
            "rustrover",
            "android studio",
            "postman",
            "sublime",
            "cursor",
            "zed",
            "cmake",
            "developer",
            "dev home",
            "x64 native tools",
            "windbg",
            "wireshark",
            "putty",
            "winscp",
            "unity",
            "godot",
        ],
    ),
    (
        Category::Office,
        &[
            "word",
            "excel",
            "powerpoint",
            "onenote",
            "outlook",
            "access",
            "publisher",
            "project",
            "visio",
            "libreoffice",
            "writer",
            "calc",
            "impress",
            "acrobat",
            "pdf",
            "notion",
            "obsidian",
            "to do",
            "calendar",
            "mail",
            "thunderbird",
            "wordpad",
            "copilot",
            "onedrive",
            "dropbox",
        ],
    ),
    (
        Category::Internet,
        &[
            "edge",
            "chrome",
            "firefox",
            "brave",
            "opera",
            "vivaldi",
            "tor browser",
            "browser",
            "teams",
            "slack",
            "discord",
            "zoom",
            "telegram",
            "whatsapp",
            "signal",
            "skype",
            "qbittorrent",
            "filezilla",
            "remote desktop",
        ],
    ),
    (
        Category::Games,
        &[
            "steam",
            "epic games",
            "xbox",
            "gog galaxy",
            "battle.net",
            "ubisoft connect",
            "ea",
            "minecraft",
            "solitaire",
            "game",
            "games",
        ],
    ),
    (
        Category::Media,
        &[
            "photos",
            "media player",
            "spotify",
            "vlc",
            "music",
            "movies",
            "video",
            "camera",
            "clipchamp",
            "paint",
            "gimp",
            "photoshop",
            "lightroom",
            "premiere",
            "illustrator",
            "audacity",
            "obs studio",
            "blender",
            "krita",
            "inkscape",
            "handbrake",
            "itunes",
            "sound recorder",
            "voice recorder",
            "davinci resolve",
            "figma",
        ],
    ),
    (
        Category::Utilities,
        &[
            "notepad",
            "notepad++",
            "calculator",
            "snipping tool",
            "clock",
            "alarms",
            "sticky notes",
            "character map",
            "magnifier",
            "narrator",
            "on-screen keyboard",
            "quick assist",
            "7-zip",
            "winrar",
            "everything",
            "powertoys",
            "microsoft store",
            "maps",
            "weather",
            "phone link",
            "keepass",
            "bitwarden",
            "1password",
            "steps recorder",
            "math input panel",
            "windows fax and scan",
            "xps viewer",
            "run",
        ],
    ),
];

/// Short names people type for common apps (`cmd`, `taskmgr`, ...).
const ALIASES: &[(&str, &[&str])] = &[
    ("terminal", &["wt"]),
    ("command prompt", &["cmd"]),
    ("task manager", &["taskmgr"]),
    ("registry editor", &["regedit"]),
    ("calculator", &["calc"]),
    ("file explorer", &["explorer"]),
    ("control panel", &["control"]),
    ("visual studio code", &["vscode"]),
    ("microsoft edge", &["browser"]),
    ("google chrome", &["browser"]),
    ("firefox", &["browser"]),
    ("settings", &["preferences", "control"]),
];

/// Picks a category for an app from its display name and id.
pub fn categorize(name: &str, id: &str) -> Category {
    let name = normalize(name);
    let words: Vec<&str> = name.split(' ').filter(|w| !w.is_empty()).collect();
    let padded = format!(" {name} ");
    let hit = |keyword: &str| {
        if keyword.contains(' ') {
            padded.contains(&format!(" {keyword} "))
        } else {
            words.contains(&keyword)
        }
    };
    if let Some((category, _)) = RULES
        .iter()
        .find(|(_, keywords)| keywords.iter().copied().any(&hit))
    {
        return *category;
    }
    // Fall back to the id, which for packaged apps names the package
    // (`Microsoft.WindowsTerminal_8wekyb3d8bbwe!App`).
    let id = id.to_lowercase();
    if id.contains("terminal") || id.contains("powershell") {
        Category::Development
    } else if id.contains("xbox") || id.contains("game") {
        Category::Games
    } else {
        Category::Other
    }
}

pub(crate) fn aliases(name: &str) -> &'static [&'static str] {
    let name = name.to_lowercase();
    ALIASES
        .iter()
        .find(|(app, _)| *app == name || name.ends_with(&format!(" {app}")))
        .map_or(&[], |(_, aliases)| aliases)
}

/// Lowercase, with punctuation other than `+ . -` turned into spaces.
fn normalize(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '+' | '.' | '-') {
                c
            } else {
                ' '
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_common_apps() {
        let cases = [
            ("Microsoft Edge", Category::Internet),
            ("Google Chrome", Category::Internet),
            ("Visual Studio Code", Category::Development),
            ("Windows PowerShell", Category::Development),
            ("Terminal", Category::Development),
            ("Word", Category::Office),
            ("Outlook (new)", Category::Office),
            ("Steam", Category::Games),
            ("Xbox", Category::Games),
            ("Spotify", Category::Media),
            ("Paint", Category::Media),
            ("Notepad", Category::Utilities),
            ("Notepad++", Category::Utilities),
            ("Calculator", Category::Utilities),
            ("Settings", Category::System),
            ("Task Manager", Category::System),
            ("File Explorer", Category::System),
            ("Codec Pack Manager", Category::Other),
            ("Some Random App", Category::Other),
        ];
        for (name, expected) in cases {
            assert_eq!(categorize(name, ""), expected, "{name}");
        }
    }

    #[test]
    fn falls_back_to_the_package_id() {
        assert_eq!(
            categorize(
                "Preview",
                "Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe!App"
            ),
            Category::Development
        );
    }

    #[test]
    fn aliases_match_whole_names() {
        assert_eq!(aliases("Command Prompt"), &["cmd"]);
        assert_eq!(aliases("Windows Terminal"), &["wt"]);
        assert!(aliases("Terminal Velocity").is_empty());
    }
}
