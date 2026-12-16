//! Pages of the Windows 11 Settings app, opened with their `ms-settings:` URI
//! (Microsoft's documented deep links). Each page is searchable by its own
//! name, by its place in Settings ("system display advanced") and by the
//! words people use for it ("refresh rate", "wallpaper", "dark mode").

use crate::{App, Category, Kind};

/// Shown between breadcrumb levels.
pub const SEPARATOR: &str = " › ";

/// `(path, uri, extra search terms)`. The path is the page's place in
/// Settings, levels separated by `>`; the last level is the page itself.
const PAGES: &[(&str, &str, &str)] = &[
    // System
    (
        "System > Display",
        "ms-settings:display",
        "screen monitor resolution scale brightness orientation hdr",
    ),
    (
        "System > Display > Advanced display",
        "ms-settings:display-advanced",
        "refresh rate hz monitor information",
    ),
    (
        "System > Display > Graphics",
        "ms-settings:display-advancedgraphics",
        "gpu graphics performance preference",
    ),
    (
        "System > Display > Night light",
        "ms-settings:nightlight",
        "blue light warm",
    ),
    (
        "System > Sound",
        "ms-settings:sound",
        "audio speakers output input microphone",
    ),
    (
        "System > Sound > All sound devices",
        "ms-settings:sound-devices",
        "audio output input",
    ),
    (
        "System > Sound > Volume mixer",
        "ms-settings:apps-volume",
        "audio app volume",
    ),
    (
        "System > Notifications",
        "ms-settings:notifications",
        "alerts banners do not disturb",
    ),
    (
        "System > Focus",
        "ms-settings:focus",
        "focus assist do not disturb",
    ),
    (
        "System > Power & battery",
        "ms-settings:powersleep",
        "sleep screen timeout power mode",
    ),
    (
        "System > Power & battery > Battery saver",
        "ms-settings:batterysaver",
        "energy saver",
    ),
    (
        "System > Storage",
        "ms-settings:storagesense",
        "disk space drives cleanup",
    ),
    (
        "System > Storage > Storage Sense",
        "ms-settings:storagepolicies",
        "cleanup temporary files",
    ),
    (
        "System > Nearby sharing",
        "ms-settings:crossdevice",
        "share files",
    ),
    (
        "System > Multitasking",
        "ms-settings:multitasking",
        "snap windows virtual desktops alt tab",
    ),
    (
        "System > For developers",
        "ms-settings:developers",
        "developer mode sudo",
    ),
    (
        "System > Activation",
        "ms-settings:activation",
        "product key license",
    ),
    (
        "System > Troubleshoot",
        "ms-settings:troubleshoot",
        "fix problems troubleshooters",
    ),
    (
        "System > Recovery",
        "ms-settings:recovery",
        "reset this pc advanced startup",
    ),
    (
        "System > Projecting to this PC",
        "ms-settings:project",
        "miracast wireless display",
    ),
    (
        "System > Remote Desktop",
        "ms-settings:remotedesktop",
        "rdp remote access",
    ),
    (
        "System > Clipboard",
        "ms-settings:clipboard",
        "clipboard history copy paste",
    ),
    (
        "System > About",
        "ms-settings:about",
        "pc name rename specs version system info",
    ),
    // Bluetooth & devices
    (
        "Bluetooth & devices > Devices",
        "ms-settings:bluetooth",
        "bluetooth pair add device",
    ),
    (
        "Bluetooth & devices > Printers & scanners",
        "ms-settings:printers",
        "printer scanner print",
    ),
    (
        "Bluetooth & devices > Phone Link",
        "ms-settings:mobile-devices",
        "phone mobile",
    ),
    (
        "Bluetooth & devices > Cameras",
        "ms-settings:camera",
        "webcam",
    ),
    (
        "Bluetooth & devices > Mouse",
        "ms-settings:mousetouchpad",
        "pointer speed scroll buttons",
    ),
    (
        "Bluetooth & devices > Touchpad",
        "ms-settings:devices-touchpad",
        "trackpad gestures",
    ),
    (
        "Bluetooth & devices > Pen & Windows Ink",
        "ms-settings:pen",
        "stylus",
    ),
    (
        "Bluetooth & devices > AutoPlay",
        "ms-settings:autoplay",
        "removable media",
    ),
    (
        "Bluetooth & devices > USB",
        "ms-settings:usb",
        "usb notifications",
    ),
    // Network & internet
    (
        "Network & internet",
        "ms-settings:network-status",
        "network status connection internet",
    ),
    (
        "Network & internet > Wi-Fi",
        "ms-settings:network-wifi",
        "wifi wireless wlan",
    ),
    (
        "Network & internet > Wi-Fi > Manage known networks",
        "ms-settings:network-wifisettings",
        "wifi saved networks forget",
    ),
    (
        "Network & internet > Ethernet",
        "ms-settings:network-ethernet",
        "wired lan ip dns",
    ),
    ("Network & internet > VPN", "ms-settings:network-vpn", "vpn"),
    (
        "Network & internet > Mobile hotspot",
        "ms-settings:network-mobilehotspot",
        "hotspot tethering share connection",
    ),
    (
        "Network & internet > Airplane mode",
        "ms-settings:network-airplanemode",
        "flight mode",
    ),
    (
        "Network & internet > Proxy",
        "ms-settings:network-proxy",
        "proxy server",
    ),
    (
        "Network & internet > Dial-up",
        "ms-settings:network-dialup",
        "modem",
    ),
    (
        "Network & internet > Advanced network settings",
        "ms-settings:network-advancedsettings",
        "network adapters reset",
    ),
    // Personalization
    (
        "Personalization",
        "ms-settings:personalization",
        "customize appearance",
    ),
    (
        "Personalization > Background",
        "ms-settings:personalization-background",
        "wallpaper desktop picture slideshow",
    ),
    (
        "Personalization > Colors",
        "ms-settings:colors",
        "dark mode light mode accent color transparency theme",
    ),
    (
        "Personalization > Themes",
        "ms-settings:themes",
        "theme desktop icons cursor",
    ),
    (
        "Personalization > Lock screen",
        "ms-settings:lockscreen",
        "lock screen picture spotlight",
    ),
    (
        "Personalization > Text input",
        "ms-settings:personalization-textinput",
        "touch keyboard emoji",
    ),
    (
        "Personalization > Start",
        "ms-settings:personalization-start",
        "start menu layout recommended",
    ),
    (
        "Personalization > Taskbar",
        "ms-settings:taskbar",
        "taskbar alignment icons system tray widgets",
    ),
    (
        "Personalization > Fonts",
        "ms-settings:fonts",
        "install fonts typeface",
    ),
    (
        "Personalization > Device usage",
        "ms-settings:deviceusage",
        "usage suggestions",
    ),
    // Apps
    (
        "Apps > Installed apps",
        "ms-settings:appsfeatures",
        "uninstall programs remove apps features",
    ),
    (
        "Apps > Default apps",
        "ms-settings:defaultapps",
        "default browser file associations open with",
    ),
    (
        "Apps > Startup",
        "ms-settings:startupapps",
        "startup apps autostart login",
    ),
    (
        "Apps > Optional features",
        "ms-settings:optionalfeatures",
        "add features",
    ),
    (
        "Apps > Apps for websites",
        "ms-settings:appsforwebsites",
        "links",
    ),
    (
        "Apps > Video playback",
        "ms-settings:videoplayback",
        "hdr video",
    ),
    ("Apps > Offline maps", "ms-settings:maps", "maps download"),
    // Accounts
    (
        "Accounts > Your info",
        "ms-settings:yourinfo",
        "account profile picture microsoft account",
    ),
    (
        "Accounts > Email & accounts",
        "ms-settings:emailandaccounts",
        "email mail accounts",
    ),
    (
        "Accounts > Sign-in options",
        "ms-settings:signinoptions",
        "password pin windows hello fingerprint face login",
    ),
    (
        "Accounts > Family",
        "ms-settings:family-group",
        "family parental controls",
    ),
    (
        "Accounts > Other users",
        "ms-settings:otherusers",
        "add user guest account",
    ),
    (
        "Accounts > Windows backup",
        "ms-settings:backup",
        "backup onedrive sync",
    ),
    (
        "Accounts > Access work or school",
        "ms-settings:workplace",
        "work school organization mdm",
    ),
    // Time & language
    (
        "Time & language > Date & time",
        "ms-settings:dateandtime",
        "clock time zone date",
    ),
    (
        "Time & language > Language & region",
        "ms-settings:regionlanguage",
        "language region country format keyboard layout",
    ),
    (
        "Time & language > Typing",
        "ms-settings:typing",
        "autocorrect spelling suggestions",
    ),
    (
        "Time & language > Speech",
        "ms-settings:speech",
        "voice speech recognition",
    ),
    // Gaming
    (
        "Gaming > Game Bar",
        "ms-settings:gaming-gamebar",
        "xbox game bar",
    ),
    (
        "Gaming > Captures",
        "ms-settings:gaming-gamedvr",
        "record screenshots game clips",
    ),
    (
        "Gaming > Game Mode",
        "ms-settings:gaming-gamemode",
        "performance",
    ),
    // Accessibility
    (
        "Accessibility > Text size",
        "ms-settings:easeofaccess-display",
        "bigger text font size",
    ),
    (
        "Accessibility > Visual effects",
        "ms-settings:easeofaccess-visualeffects",
        "animation effects transparency scrollbars",
    ),
    (
        "Accessibility > Mouse pointer and touch",
        "ms-settings:easeofaccess-mousepointer",
        "cursor size color",
    ),
    (
        "Accessibility > Text cursor",
        "ms-settings:easeofaccess-cursor",
        "caret thickness indicator",
    ),
    (
        "Accessibility > Magnifier",
        "ms-settings:easeofaccess-magnifier",
        "zoom",
    ),
    (
        "Accessibility > Color filters",
        "ms-settings:easeofaccess-colorfilter",
        "color blind grayscale",
    ),
    (
        "Accessibility > Contrast themes",
        "ms-settings:easeofaccess-highcontrast",
        "high contrast",
    ),
    (
        "Accessibility > Narrator",
        "ms-settings:easeofaccess-narrator",
        "screen reader",
    ),
    (
        "Accessibility > Audio",
        "ms-settings:easeofaccess-audio",
        "mono audio",
    ),
    (
        "Accessibility > Captions",
        "ms-settings:easeofaccess-closedcaptioning",
        "subtitles live captions",
    ),
    (
        "Accessibility > Speech",
        "ms-settings:easeofaccess-speechrecognition",
        "voice access typing",
    ),
    (
        "Accessibility > Keyboard",
        "ms-settings:easeofaccess-keyboard",
        "sticky keys filter keys on-screen keyboard",
    ),
    (
        "Accessibility > Mouse",
        "ms-settings:easeofaccess-mouse",
        "mouse keys",
    ),
    (
        "Accessibility > Eye control",
        "ms-settings:easeofaccess-eyecontrol",
        "eye tracker",
    ),
    // Privacy & security
    (
        "Privacy & security > Windows Security",
        "ms-settings:windowsdefender",
        "antivirus defender firewall virus protection",
    ),
    (
        "Privacy & security > Find my device",
        "ms-settings:findmydevice",
        "lost device location",
    ),
    (
        "Privacy & security > Device encryption",
        "ms-settings:deviceencryption",
        "bitlocker encryption",
    ),
    (
        "Privacy & security > General",
        "ms-settings:privacy-general",
        "advertising id privacy",
    ),
    (
        "Privacy & security > Diagnostics & feedback",
        "ms-settings:privacy-feedback",
        "telemetry diagnostic data",
    ),
    (
        "Privacy & security > Activity history",
        "ms-settings:privacy-activityhistory",
        "timeline",
    ),
    (
        "Privacy & security > Search permissions",
        "ms-settings:search-permissions",
        "safesearch cloud search",
    ),
    (
        "Privacy & security > Searching Windows",
        "ms-settings:cortana-windowssearch",
        "indexing search index",
    ),
    (
        "Privacy & security > Location",
        "ms-settings:privacy-location",
        "gps location permission",
    ),
    (
        "Privacy & security > Camera",
        "ms-settings:privacy-webcam",
        "webcam camera permission",
    ),
    (
        "Privacy & security > Microphone",
        "ms-settings:privacy-microphone",
        "mic microphone permission",
    ),
    (
        "Privacy & security > Notifications",
        "ms-settings:privacy-notifications",
        "notification permission",
    ),
    (
        "Privacy & security > Speech",
        "ms-settings:privacy-speech",
        "online speech recognition",
    ),
    // Windows Update
    (
        "Windows Update",
        "ms-settings:windowsupdate",
        "updates check for updates patch",
    ),
    (
        "Windows Update > Update history",
        "ms-settings:windowsupdate-history",
        "installed updates uninstall updates",
    ),
    (
        "Windows Update > Advanced options",
        "ms-settings:windowsupdate-options",
        "active hours optional updates restart",
    ),
    (
        "Windows Update > Delivery Optimization",
        "ms-settings:delivery-optimization",
        "bandwidth download",
    ),
    (
        "Windows Update > Windows Insider Program",
        "ms-settings:windowsinsider",
        "insider preview builds beta",
    ),
];

/// Every Settings page as a launchable entry: named after the page, with its
/// breadcrumb ("Settings › System › Display") as the secondary line.
pub fn settings_pages() -> Vec<App> {
    PAGES
        .iter()
        .map(|&(path, uri, extra)| {
            let levels: Vec<&str> = path.split(" > ").collect();
            let (page, parents) = levels.split_last().expect("paths are not empty");
            let detail = std::iter::once("Settings")
                .chain(parents.iter().copied())
                .collect::<Vec<_>>()
                .join(SEPARATOR);
            App {
                id: uri.to_string(),
                name: page.to_string(),
                detail,
                category: Category::Settings,
                // The full path lets "system display advanced" find the page.
                keywords: vec![format!("Settings {} {extra}", levels.join(" "))],
                kind: Kind::Setting,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{History, Searcher};

    #[test]
    fn pages_have_unique_settings_uris() {
        let pages = settings_pages();
        let mut ids: Vec<&str> = pages.iter().map(|page| page.id.as_str()).collect();
        assert!(ids.iter().all(|id| id.starts_with("ms-settings:")));
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "duplicate URIs");
    }

    #[test]
    fn breadcrumbs_lead_to_the_page() {
        let pages = settings_pages();
        let advanced = pages
            .iter()
            .find(|page| page.id == "ms-settings:display-advanced")
            .unwrap();
        assert_eq!(advanced.name, "Advanced display");
        assert_eq!(advanced.detail, "Settings › System › Display");
        let update = pages
            .iter()
            .find(|page| page.id == "ms-settings:windowsupdate")
            .unwrap();
        assert_eq!(update.detail, "Settings");
    }

    #[test]
    fn found_by_name_path_and_synonyms() {
        let mut apps = settings_pages();
        apps.push(App::new("settings-app", "Settings", ""));
        let mut searcher = Searcher::default();
        let mut top = |query: &str| {
            let hits = searcher.search(&apps, query, Category::All, &History::default(), 0);
            apps[hits[0].app].name.clone()
        };
        assert_eq!(top("advanced display"), "Advanced display");
        assert_eq!(top("system display adv"), "Advanced display");
        assert_eq!(top("refresh rate"), "Advanced display");
        assert_eq!(top("wallpaper"), "Background");
        assert_eq!(top("dark mode"), "Colors");
        assert_eq!(top("bluetooth"), "Devices");
        // The app itself still comes first for its own name.
        assert_eq!(top("settings"), "Settings");
    }

    #[test]
    fn settings_stay_out_of_all_apps() {
        let mut apps = settings_pages();
        apps.push(App::new("notepad", "Notepad", ""));
        let mut searcher = Searcher::default();
        let all = searcher.search(&apps, "", Category::All, &History::default(), 0);
        assert_eq!(all.len(), 1);
        let pages = searcher.search(&apps, "", Category::Settings, &History::default(), 0);
        assert_eq!(pages.len(), apps.len() - 1);
        // In the Settings app's order, not alphabetical.
        assert_eq!(apps[pages[0].app].name, "Display");
    }
}
