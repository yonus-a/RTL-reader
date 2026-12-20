use core::mem::size_of;
use core::ptr;

use windows_sys::core::w;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::Sleep;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VK_CONTROL, VK_LCONTROL, VK_LSHIFT, VK_RCONTROL, VK_RSHIFT, VK_SHIFT,
};

#[derive(Clone)]
pub enum CapturedContent {
    Html(Vec<u8>),
    Rtf(Vec<u8>),
    Plain(Vec<u16>),
}

struct ClipboardGuard;

impl ClipboardGuard {
    unsafe fn open_with_retry(owner: HWND) -> Option<Self> {
        for _ in 0..15 {
            if OpenClipboard(owner) != 0 {
                return Some(Self);
            }
            Sleep(10);
        }
        None
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

#[inline]
unsafe fn is_key_down(vk: i32) -> bool {
    (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
}

#[inline]
fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

unsafe fn wait_or_release_hotkey_modifiers() {
    let start = GetTickCount64();
    while GetTickCount64().wrapping_sub(start) < 500 {
        if !is_key_down(VK_SHIFT as i32)
            && !is_key_down(VK_CONTROL as i32)
            && !is_key_down(b'A' as i32)
        {
            return;
        }
        Sleep(10);
    }

    // Force key-up for any keys still held after 500ms
    let mut ups = [INPUT::default(); 5];
    let mut count = 0usize;
    for vk in [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
        b'A' as u16,
    ] {
        if is_key_down(vk as i32) {
            ups[count] = key_input(vk, true);
            count += 1;
        }
    }
    if count > 0 {
        SendInput(count as u32, ups.as_ptr(), size_of::<INPUT>() as i32);
        Sleep(10);
    }
}

unsafe fn read_clipboard_utf16_with_null() -> Option<Vec<u16>> {
    if IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 {
        return None;
    }
    let h_data = GetClipboardData(CF_UNICODETEXT as u32);
    if h_data.is_null() {
        return None;
    }
    let ptr = GlobalLock(h_data) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let mut buf = Vec::with_capacity(len + 1);
    buf.extend_from_slice(core::slice::from_raw_parts(ptr, len + 1));
    GlobalUnlock(h_data);
    Some(buf)
}

unsafe fn read_clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    if format == 0 || IsClipboardFormatAvailable(format) == 0 {
        return None;
    }
    let h_data = GetClipboardData(format);
    if h_data.is_null() {
        return None;
    }
    let max_size = GlobalSize(h_data);
    if max_size == 0 {
        return None;
    }
    let ptr = GlobalLock(h_data) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let raw = core::slice::from_raw_parts(ptr, max_size);
    let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let result = if len > 0 { Some(raw[..len].to_vec()) } else { None };
    GlobalUnlock(h_data);
    result
}

unsafe fn restore_clipboard(owner: HWND, prev: Option<Vec<u16>>, was_empty: bool) {
    if prev.is_none() && !was_empty {
        return;
    }
    let Some(_guard) = ClipboardGuard::open_with_retry(owner) else {
        return;
    };
    EmptyClipboard();
    if let Some(buf) = prev {
        let byte_len = buf.len() * size_of::<u16>();
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if !h_mem.is_null() {
            let dst = GlobalLock(h_mem) as *mut u16;
            if !dst.is_null() {
                ptr::copy_nonoverlapping(buf.as_ptr(), dst, buf.len());
                GlobalUnlock(h_mem);
                if SetClipboardData(CF_UNICODETEXT as u32, h_mem).is_null() {
                    GlobalFree(h_mem);
                }
            } else {
                GlobalFree(h_mem);
            }
        }
    }
}

pub fn capture_selected_content(owner: HWND) -> Option<CapturedContent> {
    unsafe {
        // 1. Ensure Shift, Ctrl, and A are released before sending Ctrl+C
        wait_or_release_hotkey_modifiers();

        // 2. Save current Unicode clipboard content
        let mut prev_text: Option<Vec<u16>> = None;
        let mut was_empty = false;
        if let Some(_guard) = ClipboardGuard::open_with_retry(owner) {
            was_empty = CountClipboardFormats() == 0;
            prev_text = read_clipboard_utf16_with_null();
        }

        // 3. Simulate Ctrl+C
        let seq_before = GetClipboardSequenceNumber();
        let inputs = [
            key_input(VK_CONTROL, false),
            key_input(b'C' as u16, false),
            key_input(b'C' as u16, true),
            key_input(VK_CONTROL, true),
        ];
        SendInput(4, inputs.as_ptr(), size_of::<INPUT>() as i32);

        // 4. Poll clipboard sequence number every 10ms up to 500ms
        let mut changed = false;
        let start = GetTickCount64();
        while GetTickCount64().wrapping_sub(start) < 500 {
            if GetClipboardSequenceNumber() != seq_before {
                changed = true;
                break;
            }
            Sleep(10);
        }

        if !changed {
            return None;
        }

        // Brief settle so apps writing multiple clipboard formats finish populating HTML/RTF
        Sleep(20);

        // 5. Read HTML Format, Rich Text Format, and CF_UNICODETEXT with retry
        let cf_html = RegisterClipboardFormatW(w!("HTML Format"));
        let cf_rtf = RegisterClipboardFormatW(w!("Rich Text Format"));

        let mut plain: Option<Vec<u16>> = None;
        let mut html: Option<Vec<u8>> = None;
        let mut rtf: Option<Vec<u8>> = None;

        if let Some(_guard) = ClipboardGuard::open_with_retry(owner) {
            if let Some(mut buf) = read_clipboard_utf16_with_null() {
                if buf.last() == Some(&0) {
                    buf.pop();
                }
                plain = Some(buf);
            }
            html = read_clipboard_bytes(cf_html);
            if html.is_none() {
                rtf = read_clipboard_bytes(cf_rtf);
            }
        }

        // 6. Restore previous clipboard content
        restore_clipboard(owner, prev_text, was_empty);

        let plain_buf = plain?;
        if is_utf16_blank(&plain_buf) {
            return None;
        }

        let plain_text = String::from_utf16_lossy(&plain_buf);
        if let Some(h) = html {
            let prefer_md = match crate::rtf::classify_html_markup(&h) {
                crate::rtf::HtmlKind::RichRendered => false,
                crate::rtf::HtmlKind::CodeBlock => crate::md::looks_like_strong_markdown(&plain_text),
                crate::rtf::HtmlKind::PlainWrapper => crate::md::looks_like_markdown(&plain_text),
            };
            if prefer_md {
                Some(CapturedContent::Plain(plain_buf))
            } else {
                Some(CapturedContent::Html(h))
            }
        } else if let Some(r) = rtf {
            if crate::md::looks_like_markdown(&plain_text) {
                Some(CapturedContent::Plain(plain_buf))
            } else {
                Some(CapturedContent::Rtf(r))
            }
        } else {
            Some(CapturedContent::Plain(plain_buf))
        }
    }
}

fn is_utf16_blank(utf16: &[u16]) -> bool {
    utf16.iter().all(|&c| {
        matches!(
            c,
            0x0000
                | 0x0009..=0x000D
                | 0x0020
                | 0x0085
                | 0x00A0
                | 0x2000..=0x200F
                | 0x2028..=0x202F
                | 0xFEFF
        )
    })
}
