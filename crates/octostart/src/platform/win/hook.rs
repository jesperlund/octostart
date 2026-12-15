//! Low-level keyboard hook that turns a *bare* Win key tap into a toggle signal
//! and stops the native Start menu from opening.
//!
//! How the native Start menu is suppressed: Explorer opens Start when it sees
//! Win-down followed by Win-up with no other key in between. When we see such
//! a tap, we swallow the real Win-up and inject `[0xE8 down, 0xE8 up, Win up]`
//! instead. 0xE8 is an unassigned virtual key, so nothing reacts to it, but it
//! makes Explorer think a Win+key chord happened. As a side effect, injecting
//! input from this process also grants it the right to take the foreground,
//! which `panel::bring_to_foreground` relies on.
//!
//! The hook callback must return fast: if it exceeds `LowLevelHooksTimeout`
//! (about 1 s), Windows silently removes the hook. It only touches atomics and
//! sends on an unbounded channel.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use futures::channel::mpsc::UnboundedSender;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, SetWindowsHookExW,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::Signal;

/// Unassigned virtual key used to "mask" the Win key release.
const VK_MASK: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Tags input we inject so it is recognisable in logs and debuggers.
const OCTOSTART_EXTRA_INFO: usize = 0x0C70_57A7;

/// When false, the hook passes everything through and the native Start menu works.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

static SENDER: OnceLock<UnboundedSender<Signal>> = OnceLock::new();
/// A Win key is physically held.
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
/// Another key was pressed while Win was held (Win+E, Win+Shift+S, …).
static CHORD: AtomicBool = AtomicBool::new(false);

/// Installs the hook on the calling thread. That thread must pump messages.
pub fn install(tx: UnboundedSender<Signal>) -> windows::core::Result<HHOOK> {
    let _ = SENDER.set(tx);
    unsafe {
        let module = GetModuleHandleW(None)?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(module.into()), 0)
    }
}

pub fn send(signal: Signal) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.unbounded_send(signal);
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_KEYBOARD_LL with HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if handle_event(event, wparam.0 as u32) {
            return LRESULT(1); // swallow
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Returns true if the event must be swallowed.
fn handle_event(event: &KBDLLHOOKSTRUCT, message: u32) -> bool {
    // Ignore everything injected, ours included, so we never react to our own
    // masking keys (or to other tools' synthetic input).
    if (event.flags & LLKHF_INJECTED).0 != 0 {
        return false;
    }

    let vk = VIRTUAL_KEY(event.vkCode as u16);
    let is_win = vk == VK_LWIN || vk == VK_RWIN;
    let is_down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let is_up = matches!(message, WM_KEYUP | WM_SYSKEYUP);

    if !is_win {
        if is_down && WIN_DOWN.load(Ordering::Relaxed) {
            CHORD.store(true, Ordering::Relaxed);
        }
        return false;
    }

    if is_down {
        // Auto-repeat sends repeated key-downs; only the first starts a tap.
        if !WIN_DOWN.swap(true, Ordering::Relaxed) {
            CHORD.store(false, Ordering::Relaxed);
        }
        return false;
    }

    if is_up {
        let was_down = WIN_DOWN.swap(false, Ordering::Relaxed);
        let bare_tap = was_down && !CHORD.load(Ordering::Relaxed);
        if bare_tap && ENABLED.load(Ordering::Relaxed) {
            let at = Instant::now();
            if inject_masked_release(vk) {
                send(Signal::Toggle { at });
                return true;
            }
            // Injection failed (e.g. blocked by UIPI): let the real key-up through
            // so Win is never left logically stuck; the native Start menu opens.
            log::warn!("SendInput failed; letting the Win key through");
        }
    }
    false
}

fn inject_masked_release(win: VIRTUAL_KEY) -> bool {
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OCTOSTART_EXTRA_INFO,
            },
        },
    };
    let inputs = [
        key(VK_MASK, KEYBD_EVENT_FLAGS(0)),
        key(VK_MASK, KEYEVENTF_KEYUP),
        key(win, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}
