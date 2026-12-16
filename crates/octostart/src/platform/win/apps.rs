//! The app index on Windows: everything in the shell's Applications folder
//! (`shell:AppsFolder`), which is exactly what Start's "All apps" lists:
//! Start Menu shortcuts (all users and per user) plus packaged Store apps,
//! each with its display name, AppUserModelID or target path, and icon.
//!
//! Enumeration and icon extraction are COM calls that can take a while (a
//! few hundred apps, icons rendered by the shell), so they run on a
//! dedicated STA thread and stream results to the UI: names first, icons
//! after, in batches.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use futures::channel::mpsc::UnboundedSender;
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use octostart_core::{App, Kind};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItemImageFactory,
    KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHGetKnownFolderItem, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, Interface as _, PCWSTR};

use crate::platform::IndexEvent;

/// Icons are sent to the UI in batches of this many, so the first screenful
/// shows up quickly without a re-render per icon.
const ICON_BATCH: usize = 24;

/// Handle for asking the index thread to scan again.
pub struct Indexer {
    requests: Sender<()>,
}

impl Indexer {
    pub fn rescan(&self) {
        let _ = self.requests.send(());
    }
}

/// Starts the index thread. It scans at once, then again on every
/// [`Indexer::rescan`]. Icons are `icon_px` square, in physical pixels.
pub fn start_indexer(icon_px: u32, events: UnboundedSender<IndexEvent>) -> Indexer {
    let (requests, rx) = channel();
    std::thread::Builder::new()
        .name("octostart-index".into())
        .spawn(move || run(icon_px, rx, events))
        .expect("failed to spawn index thread");
    Indexer { requests }
}

fn run(icon_px: u32, requests: Receiver<()>, events: UnboundedSender<IndexEvent>) {
    if let Err(error) =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()
    {
        log::error!("app index: COM initialization failed: {error}");
        return;
    }
    // Ids whose icons the UI already has; only new apps get icons on a rescan.
    let mut have_icons: HashSet<String> = HashSet::new();
    loop {
        let started = std::time::Instant::now();
        match unsafe { scan() } {
            Ok(items) => {
                let mut apps: Vec<App> = items.iter().map(|(app, _)| app.clone()).collect();
                apps.extend(octostart_core::settings_pages());
                log::info!(
                    "app index: {} apps in {:.0} ms",
                    apps.len(),
                    started.elapsed().as_secs_f64() * 1000.
                );
                if events.unbounded_send(IndexEvent::Apps(apps)).is_err() {
                    return;
                }
                let mut batch = Vec::new();
                for (app, item) in &items {
                    if have_icons.contains(&app.id) {
                        continue;
                    }
                    if let Some(icon) = unsafe { icon(item, icon_px) } {
                        batch.push((app.id.clone(), icon));
                    }
                    have_icons.insert(app.id.clone());
                    if batch.len() >= ICON_BATCH {
                        let full = std::mem::take(&mut batch);
                        if events.unbounded_send(IndexEvent::Icons(full)).is_err() {
                            return;
                        }
                    }
                }
                if !batch.is_empty() && events.unbounded_send(IndexEvent::Icons(batch)).is_err() {
                    return;
                }
                log::info!(
                    "app index: icons done after {:.0} ms",
                    started.elapsed().as_secs_f64() * 1000.
                );
            }
            Err(error) => log::error!("app index: scan failed: {error}"),
        }

        // Block until asked again; collapse a burst of requests into one scan.
        if requests.recv().is_err() {
            return;
        }
        while requests.try_recv().is_ok() {}
    }
}

unsafe fn scan() -> windows::core::Result<Vec<(App, IShellItem)>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut apps = Vec::new();
        let mut seen = HashSet::new();
        loop {
            let mut slot = [None];
            let mut fetched = 0u32;
            items.Next(&mut slot, Some(&mut fetched))?;
            let Some(item) = slot[0].take().filter(|_| fetched == 1) else {
                break;
            };
            let (Some(name), Some(id)) = (
                display_name(&item, SIGDN_NORMALDISPLAY),
                display_name(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            if !is_app(&name, &id) || !seen.insert(id.clone()) {
                continue;
            }
            apps.push((app_for(name, id), item));
        }
        Ok(apps)
    }
}

/// Builds the core model. Desktop apps are identified by a path (often
/// relative to a known folder, `{GUID}\Vendor\app.exe`); packaged apps and
/// shortcuts with an explicit identity by an AppUserModelID.
fn app_for(name: String, id: String) -> App {
    let file = id
        .rsplit(['\\', '/'])
        .next()
        .filter(|file| file.contains('.') && id.contains('\\'))
        .map(str::to_string);
    match file {
        Some(file) => {
            let stem = file
                .rsplit_once('.')
                .map_or(file.as_str(), |(stem, _)| stem)
                .to_string();
            App::new(id, name, file).with_keyword(stem)
        }
        None => App::new(id, name, ""),
    }
}

/// Leaves out what Start's list also contains but nobody launches from a
/// search: uninstallers, readmes, manuals and web links.
fn is_app(name: &str, id: &str) -> bool {
    let name = name.to_lowercase();
    let id = id.to_lowercase();
    const NOISE: &[&str] = &[
        "uninstall",
        "readme",
        "read me",
        "release notes",
        "license",
        "documentation",
        "user guide",
        "user manual",
        "website",
    ];
    const DOCUMENTS: &[&str] = &[
        ".url", ".chm", ".txt", ".pdf", ".htm", ".html", ".rtf", ".md", ".hlp", ".ini", ".log",
    ];
    !NOISE.iter().any(|noise| name.contains(noise))
        && !DOCUMENTS.iter().any(|extension| id.ends_with(extension))
        && !id.starts_with("http:")
        && !id.starts_with("https:")
}

unsafe fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let raw = item.GetDisplayName(kind).ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const c_void));
        name.filter(|name| !name.trim().is_empty())
    }
}

/// The item's icon as the shell renders it, converted to straight-alpha
/// BGRA, which is what GPUI's `RenderImage` expects.
unsafe fn icon(item: &IShellItem, px: u32) -> Option<Arc<RenderImage>> {
    unsafe {
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let size = SIZE {
            cx: px as i32,
            cy: px as i32,
        };
        let bitmap = factory
            .GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let pixels = bitmap_pixels(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let (width, height, mut bgra) = pixels?;
        unpremultiply(&mut bgra);
        let buffer = RgbaImage::from_raw(width, height, bgra)?;
        Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
    }
}

/// Reads a bitmap as top-down 32-bit BGRA (premultiplied, as the shell makes it).
unsafe fn bitmap_pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut info = BITMAP::default();
        let read = GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<BITMAP>() as i32,
            Some(&mut info as *mut BITMAP as *mut c_void),
        );
        if read == 0 || info.bmWidth <= 0 || info.bmHeight == 0 {
            return None;
        }
        let (width, height) = (info.bmWidth as u32, info.bmHeight.unsigned_abs());
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative: top-down rows.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        (lines == height as i32).then_some((width, height, pixels))
    }
}

/// Premultiplied to straight alpha, in place. Old-style icons without an
/// alpha channel come back fully transparent; those are made opaque.
fn unpremultiply(bgra: &mut [u8]) {
    if bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
        bgra.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|px| px[3] = 255);
        return;
    }
    for px in bgra.as_chunks_mut::<4>().0 {
        let alpha = px[3] as u32;
        if alpha != 0 && alpha != 255 {
            for channel in &mut px[..3] {
                *channel = ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

/// Launches through the shell, exactly like clicking the app in Start, so
/// packaged apps, shortcuts with arguments and "run as" settings all work.
/// Settings pages open their `ms-settings:` URI.
pub fn launch_app(app: &App) {
    let target = match app.kind {
        Kind::App => format!(r"shell:AppsFolder\{}", app.id),
        Kind::Setting => app.id.clone(),
    };
    // ShellExecuteEx can block for a moment (and needs COM): keep it off the UI thread.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        // We are the foreground process right now; let the app take over.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let file = HSTRING::from(target.as_str());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if let Err(error) = ShellExecuteExW(&mut info) {
            log::error!("failed to launch {target}: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_documents_and_uninstallers() {
        assert!(is_app(
            "Notepad++",
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\notepad++.exe"
        ));
        assert!(is_app(
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        ));
        assert!(!is_app("Uninstall Foo", r"{GUID}\Foo\uninst.exe"));
        assert!(!is_app("Foo Website", "https://example.com"));
        assert!(!is_app("Foo Manual", r"{GUID}\Foo\manual.pdf"));
    }

    #[test]
    fn desktop_apps_get_their_file_as_detail_and_keyword() {
        let app = app_for(
            "Command Prompt".into(),
            r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe".into(),
        );
        assert_eq!(app.detail, "cmd.exe");
        assert!(app.keywords.contains(&"cmd".to_string()));
        let store = app_for(
            "Calculator".into(),
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(),
        );
        assert_eq!(store.detail, "");
    }

    #[test]
    fn unpremultiplies() {
        let mut px = [64, 32, 0, 128, 0, 0, 0, 0];
        unpremultiply(&mut px);
        assert_eq!(px, [128, 64, 0, 128, 0, 0, 0, 0]);
        let mut opaque = [10, 20, 30, 0];
        unpremultiply(&mut opaque);
        assert_eq!(opaque, [10, 20, 30, 255]);
    }
}
