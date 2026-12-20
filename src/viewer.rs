use core::cell::{Cell, RefCell};
use core::mem::{size_of, zeroed};
use core::ptr;

use windows_sys::core::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, FillRect, GetDC, GetMonitorInfoW, GetTextMetricsW, MonitorFromPoint,
    MonitorFromWindow, ReleaseDC, SelectObject, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    COLOR_WINDOW, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_BOLD, FW_NORMAL, HBRUSH, HDC,
    HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, TEXTMETRICW,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::System::WindowsProgramming::MulDiv;
use windows_sys::Win32::UI::Controls::{EM_SETSEL, NMHDR};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_ADD, VK_CONTROL, VK_ESCAPE, VK_OEM_MINUS, VK_OEM_PLUS, VK_SHIFT,
    VK_SUBTRACT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, LoadCursorW, MoveWindow, PostMessageW, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, ES_AUTOVSCROLL,
    ES_MULTILINE, ES_READONLY, ES_RIGHT, HMENU, IDC_ARROW, MINMAXINFO, MSG, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_NOTIFY, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE,
    WNDCLASSEXW, WS_CHILD, WS_EX_LEFTSCROLLBAR, WS_EX_RIGHT, WS_EX_RTLREADING, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE, WS_VSCROLL,
};

use crate::clipboard::CapturedContent;
use crate::config::{self, FontConfig};
use crate::rtf;
use crate::theme::{self, ThemeState};

const VIEWER_CLASS: windows_sys::core::PCWSTR = w!("RtlReaderViewerClass");
const ID_EDIT: usize = 1002;
const EXTRA_LINES: i32 = 5;

// RichEdit & Edit constants from Richedit.h / WinUser.h
const WM_USER: u32 = 0x0400;
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_EXLIMITTEXT: u32 = WM_USER + 53;
#[cfg(test)]
const EM_GETPARAFORMAT: u32 = WM_USER + 61;
const EM_REQUESTRESIZE: u32 = WM_USER + 65;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const EM_SETEVENTMASK: u32 = WM_USER + 69;
const EM_SETPARAFORMAT: u32 = WM_USER + 71;
const EM_SETTARGETDEVICE: u32 = WM_USER + 72;
const EM_STREAMIN: u32 = WM_USER + 73;
const EM_SETLANGOPTIONS: u32 = WM_USER + 120;
const EM_GETLANGOPTIONS: u32 = WM_USER + 121;
const EM_SETBIDIOPTIONS: u32 = WM_USER + 200;
const EM_SETTYPOGRAPHYOPTIONS: u32 = WM_USER + 202;
const EM_SETEDITSTYLE: u32 = WM_USER + 204;
const EN_REQUESTRESIZE: u32 = 0x0701;
const ENM_REQUESTRESIZE: isize = 0x0004_0000;
const SES_BIDI: usize = 4096;
const SF_RTF: usize = 0x0002;
const SPF_SETDEFAULT: usize = 0x0004;
const PFM_ALIGNMENT: u32 = 0x0000_0008;
const PFM_RTLPARA: u32 = 0x0001_0000;
const PFE_RTLPARA: u16 = 0x0001;
const PFA_RIGHT: u16 = 2;
const BOM_CONTEXTREADING: u16 = 0x0008;
const BOM_CONTEXTALIGNMENT: u16 = 0x0010;
const BOM_UNICODEBIDI: u16 = 0x0080;
const BOE_FORCERECALC: u16 = 0x0020;
const BOE_UNICODEBIDI: u16 = 0x0080;
const TO_ADVANCEDTYPOGRAPHY: usize = 0x0001;
const TO_ADVANCEDLAYOUT: usize = 0x0008;
const IMF_AUTOFONT: usize = 0x0002;
const IMF_UIFONTS: usize = 0x0020;

#[repr(C, packed(4))]
struct ParaFormat2 {
    cb_size: u32,
    dw_mask: u32,
    w_numbering: u16,
    w_effects: u16,
    dx_start_indent: i32,
    dx_right_indent: i32,
    dx_offset: i32,
    w_alignment: u16,
    c_tab_count: i16,
    rgx_tabs: [i32; 32],
    dy_space_before: i32,
    dy_space_after: i32,
    dy_line_spacing: i32,
    s_style: i16,
    b_line_spacing_rule: u8,
    b_outline_level: u8,
    w_shading_weight: u16,
    w_shading_style: u16,
    w_numbering_start: u16,
    w_numbering_style: u16,
    w_numbering_tab: u16,
    w_border_space: u16,
    w_border_width: u16,
    w_borders: u16,
}

#[repr(C, packed(4))]
struct BidiOptions {
    cb_size: u32,
    w_mask: u16,
    w_effects: u16,
}

#[repr(C)]
struct ReqResize {
    nmhdr: NMHDR,
    rc: RECT,
}

#[repr(C, packed(4))]
struct EditStream {
    dw_cookie: usize,
    dw_error: u32,
    pfn_callback:
        unsafe extern "system" fn(dw_cookie: usize, pb_buff: *mut u8, cb: i32, pcb: *mut i32) -> u32,
}

struct StreamCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

unsafe extern "system" fn rtf_stream_callback(
    dw_cookie: usize,
    pb_buff: *mut u8,
    cb: i32,
    pcb: *mut i32,
) -> u32 {
    if dw_cookie == 0 || pb_buff.is_null() || pcb.is_null() || cb <= 0 {
        return 1;
    }
    let cursor = &mut *(dw_cookie as *mut StreamCursor<'_>);
    let remaining = cursor.bytes.len().saturating_sub(cursor.pos);
    let to_copy = remaining.min(cb as usize);
    if to_copy > 0 {
        ptr::copy_nonoverlapping(cursor.bytes.as_ptr().add(cursor.pos), pb_buff, to_copy);
        cursor.pos += to_copy;
    }
    *pcb = to_copy as i32;
    0
}

struct ViewerState {
    hwnd: Cell<HWND>,
    edit: Cell<HWND>,
    font: Cell<HFONT>,
    requested_height: Cell<i32>,
    theme: ThemeState,
    font_cfg: RefCell<Option<FontConfig>>,
    last_content: RefCell<Option<CapturedContent>>,
}

impl ViewerState {
    const fn new() -> Self {
        Self {
            hwnd: Cell::new(ptr::null_mut()),
            edit: Cell::new(ptr::null_mut()),
            font: Cell::new(ptr::null_mut()),
            requested_height: Cell::new(0),
            theme: ThemeState::new(),
            font_cfg: RefCell::new(None),
            last_content: RefCell::new(None),
        }
    }
}

thread_local! {
    static STATE: ViewerState = const { ViewerState::new() };
}

fn current_font_config() -> FontConfig {
    STATE.with(|s| {
        if let Ok(mut slot) = s.font_cfg.try_borrow_mut() {
            if let Some(cfg) = slot.as_ref() {
                return cfg.clone();
            }
            let loaded = FontConfig::load();
            *slot = Some(loaded.clone());
            return loaded;
        }
        FontConfig::default()
    })
}

pub fn register_class() -> bool {
    unsafe {
        if LoadLibraryW(w!("msftedit.dll")).is_null() {
            return false;
        }

        let hinstance = GetModuleHandleW(ptr::null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(viewer_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: crate::load_app_icon(false),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
            lpszMenuName: ptr::null(),
            lpszClassName: VIEWER_CLASS,
            hIconSm: crate::load_app_icon(true),
        };
        RegisterClassExW(&wc) != 0
    }
}

pub fn handle_message(msg: &MSG) -> bool {
    let (viewer, edit) = STATE.with(|s| (s.hwnd.get(), s.edit.get()));
    if viewer.is_null() || (msg.hwnd != viewer && msg.hwnd != edit) {
        return false;
    }

    if msg.message == WM_KEYDOWN {
        if msg.wParam == VK_ESCAPE as usize {
            unsafe { PostMessageW(viewer, WM_CLOSE, 0, 0) };
            return true;
        }
        unsafe {
            let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            if ctrl && !shift {
                if msg.wParam == b'A' as usize {
                    if !edit.is_null() {
                        SendMessageW(edit, EM_SETSEL, 0, -1);
                    }
                    return true;
                }
                if msg.wParam == VK_OEM_PLUS as usize || msg.wParam == VK_ADD as usize {
                    adjust_font_size(1);
                    return true;
                }
                if msg.wParam == VK_OEM_MINUS as usize || msg.wParam == VK_SUBTRACT as usize {
                    adjust_font_size(-1);
                    return true;
                }
                if msg.wParam == b'0' as usize {
                    set_font_config(FontConfig {
                        size_pt: FontConfig::default().size_pt,
                        ..current_font_config()
                    });
                    return true;
                }
            }
        }
    }
    false
}

pub fn open_font_dialog(fallback_owner: HWND) {
    let viewer = STATE.with(|s| s.hwnd.get());
    let owner = if !viewer.is_null() && unsafe { IsWindow(viewer) } != 0 {
        viewer
    } else {
        unsafe { SetForegroundWindow(fallback_owner) };
        fallback_owner
    };

    let current = current_font_config();
    if let Some(chosen) = config::show_font_dialog(owner, &current) {
        set_font_config(chosen);
    }
}

fn adjust_font_size(delta: i32) {
    let mut cfg = current_font_config();
    let next = (cfg.size_pt + delta).clamp(8, 36);
    if next != cfg.size_pt {
        cfg.size_pt = next;
        set_font_config(cfg);
    }
}

fn set_font_config(cfg: FontConfig) {
    cfg.save();
    STATE.with(|s| {
        if let Ok(mut slot) = s.font_cfg.try_borrow_mut() {
            *slot = Some(cfg.clone());
        }
    });

    unsafe {
        let viewer = STATE.with(|s| s.hwnd.get());
        let edit = STATE.with(|s| s.edit.get());
        if viewer.is_null() || IsWindow(viewer) == 0 || edit.is_null() {
            return;
        }

        let dpi = GetDpiForWindow(viewer).max(96);
        let new_font = create_rtl_font(dpi, &cfg);
        if !new_font.is_null() {
            let old_font = STATE.with(|s| s.font.replace(new_font));
            SendMessageW(edit, WM_SETFONT, new_font as WPARAM, 1);
            if !old_font.is_null() {
                DeleteObject(old_font);
            }
        }

        let is_dark = STATE.with(|s| s.theme.is_dark());
        let cached = STATE.with(|s| {
            s.last_content
                .try_borrow()
                .ok()
                .and_then(|opt| opt.clone())
        });
        if let Some(content) = cached {
            stream_content_to_edit(edit, &content, is_dark, &cfg);
            let wa = get_target_work_area(Some(viewer));
            let work_w = (wa.right - wa.left).max(400);
            let win_w = ((work_w * 70) / 100).max(320);
            fit_window_height(viewer, edit, &wa, win_w);
        }
    }
}

pub fn show_with_content(content: CapturedContent) {
    unsafe {
        let mut viewer = STATE.with(|s| s.hwnd.get());
        let created_now = viewer.is_null() || IsWindow(viewer) == 0;
        if created_now {
            viewer = create_viewer_window();
            if viewer.is_null() {
                return;
            }
            STATE.with(|s| s.hwnd.set(viewer));
        } else {
            STATE.with(|s| {
                let was_dark = s.theme.is_dark();
                s.theme.refresh();
                if s.theme.is_dark() != was_dark {
                    let edit = s.edit.get();
                    s.theme.apply_to_window(viewer, edit);
                    if !edit.is_null() {
                        SendMessageW(edit, EM_SETBKGNDCOLOR, 0, s.theme.bg_color() as isize);
                    }
                }
            });
        }

        let edit = STATE.with(|s| s.edit.get());
        let is_dark = STATE.with(|s| s.theme.is_dark());
        let cfg = current_font_config();
        let wa = get_target_work_area(if created_now { None } else { Some(viewer) });
        let work_w = (wa.right - wa.left).max(400);
        let work_h = (wa.bottom - wa.top).max(300);
        let win_w = ((work_w * 70) / 100).max(320);

        // Size width to 70% before streaming so RichEdit wraps text at the exact target width
        let mut cur_rc: RECT = zeroed();
        GetWindowRect(viewer, &mut cur_rc);
        let temp_h = (cur_rc.bottom - cur_rc.top).max((work_h * 50) / 100);
        SetWindowPos(
            viewer,
            ptr::null_mut(),
            0,
            0,
            win_w,
            temp_h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );

        if !edit.is_null() {
            stream_content_to_edit(edit, &content, is_dark, &cfg);
            fit_window_height(viewer, edit, &wa, win_w);
        }

        STATE.with(|s| {
            if let Ok(mut slot) = s.last_content.try_borrow_mut() {
                *slot = Some(content);
            }
        });

        bring_to_foreground(viewer, edit);
    }
}

pub fn close_if_open() {
    let viewer = STATE.with(|s| s.hwnd.get());
    if !viewer.is_null() && unsafe { IsWindow(viewer) } != 0 {
        unsafe { DestroyWindow(viewer) };
    }
    STATE.with(|s| s.theme.cleanup());
}

unsafe fn get_target_work_area(viewer: Option<HWND>) -> RECT {
    let hmon = match viewer {
        Some(hwnd) => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        None => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        }
    };
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        mi.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

unsafe fn measure_line_height(viewer: HWND) -> i32 {
    let font = STATE.with(|s| s.font.get());
    if !font.is_null() {
        let hdc = GetDC(viewer);
        if !hdc.is_null() {
            let old = SelectObject(hdc, font);
            let mut tm: TEXTMETRICW = zeroed();
            let ok = GetTextMetricsW(hdc, &mut tm);
            SelectObject(hdc, old);
            ReleaseDC(viewer, hdc);
            if ok != 0 && tm.tmHeight > 0 {
                return tm.tmHeight + tm.tmExternalLeading;
            }
        }
    }
    let dpi = GetDpiForWindow(viewer).max(96);
    MulDiv(20, dpi as i32, 96)
}

unsafe fn fit_window_height(viewer: HWND, edit: HWND, wa: &RECT, win_w: i32) {
    let line_h = measure_line_height(viewer);
    STATE.with(|s| s.requested_height.set(0));
    SendMessageW(edit, EM_REQUESTRESIZE, 0, 0);

    let mut content_h = STATE.with(|s| s.requested_height.get());
    if content_h <= 0 {
        let lines = (SendMessageW(edit, EM_GETLINECOUNT, 0, 0) as i32).max(1);
        content_h = lines * line_h + 16;
    }

    let desired_client_h = content_h + (EXTRA_LINES * line_h);

    let mut win_rc: RECT = zeroed();
    let mut cli_rc: RECT = zeroed();
    GetWindowRect(viewer, &mut win_rc);
    GetClientRect(viewer, &mut cli_rc);
    let frame_h = ((win_rc.bottom - win_rc.top) - (cli_rc.bottom - cli_rc.top)).max(0);

    let work_w = wa.right - wa.left;
    let work_h = wa.bottom - wa.top;
    let min_h = ((work_h * 50) / 100)
        .max(line_h * (EXTRA_LINES + 1) + frame_h)
        .min(work_h);
    let win_h = (desired_client_h + frame_h).clamp(min_h, work_h);

    let x = wa.left + (work_w - win_w) / 2;
    let y = wa.top + (work_h - win_h) / 2;

    SetWindowPos(
        viewer,
        ptr::null_mut(),
        x,
        y,
        win_w,
        win_h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

unsafe fn enforce_edit_rtl(edit: HWND, apply_to_selection: bool) {
    let bidi = BidiOptions {
        cb_size: size_of::<BidiOptions>() as u32,
        w_mask: BOM_CONTEXTREADING | BOM_CONTEXTALIGNMENT | BOM_UNICODEBIDI,
        w_effects: BOE_UNICODEBIDI | if apply_to_selection { BOE_FORCERECALC } else { 0 },
    };
    SendMessageW(
        edit,
        EM_SETBIDIOPTIONS,
        0,
        &bidi as *const BidiOptions as isize,
    );

    let mut pf: ParaFormat2 = zeroed();
    pf.cb_size = size_of::<ParaFormat2>() as u32;
    pf.dw_mask = PFM_RTLPARA | PFM_ALIGNMENT;
    pf.w_effects = PFE_RTLPARA;
    pf.w_alignment = PFA_RIGHT;
    SendMessageW(
        edit,
        EM_SETPARAFORMAT,
        SPF_SETDEFAULT,
        &pf as *const ParaFormat2 as isize,
    );
    if apply_to_selection {
        SendMessageW(edit, EM_SETSEL, 0, -1);
        SendMessageW(edit, EM_SETPARAFORMAT, 0, &pf as *const ParaFormat2 as isize);
    }
}

unsafe fn stream_content_to_edit(
    edit: HWND,
    content: &CapturedContent,
    is_dark: bool,
    cfg: &FontConfig,
) {
    let rtf_owned: Vec<u8> = match content {
        CapturedContent::Html(html) => rtf::cf_html_to_rtf(html, is_dark, cfg),
        CapturedContent::Rtf(rtf) => rtf::sanitize_external_rtf(rtf, is_dark),
        CapturedContent::Plain(utf16) => rtf::plain_utf16_to_rtf(utf16, is_dark, cfg),
    };

    let mut cursor = StreamCursor {
        bytes: &rtf_owned,
        pos: 0,
    };
    let mut es = EditStream {
        dw_cookie: &mut cursor as *mut StreamCursor<'_> as usize,
        dw_error: 0,
        pfn_callback: rtf_stream_callback,
    };
    SendMessageW(edit, EM_STREAMIN, SF_RTF, &mut es as *mut EditStream as isize);
    enforce_edit_rtl(edit, true);
    SendMessageW(edit, EM_SETSEL, 0, 0);
}

unsafe fn bring_to_foreground(viewer: HWND, edit: HWND) {
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.is_null() {
        GetWindowThreadProcessId(fg, ptr::null_mut())
    } else {
        0
    };
    let cur_tid = GetCurrentThreadId();
    let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;

    ShowWindow(
        viewer,
        if IsIconic(viewer) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        },
    );
    SetForegroundWindow(viewer);
    BringWindowToTop(viewer);
    if !edit.is_null() {
        SetFocus(edit);
    }

    if attached {
        AttachThreadInput(cur_tid, fg_tid, 0);
    }
}

unsafe fn create_rtl_font(dpi: u32, cfg: &FontConfig) -> HFONT {
    let height = -MulDiv(cfg.size_pt, dpi as i32, 72);
    let face = cfg.face_name_utf16();
    CreateFontW(
        height,
        0,
        0,
        0,
        if cfg.bold { FW_BOLD } else { FW_NORMAL } as i32,
        u32::from(cfg.italic),
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        face.as_ptr(),
    )
}

unsafe fn create_viewer_window() -> HWND {
    let hinstance = GetModuleHandleW(ptr::null());
    let wa = get_target_work_area(None);
    let dpi = GetDpiForSystem().max(96);
    let work_w = (wa.right - wa.left).max(400);
    let work_h = (wa.bottom - wa.top).max(300);
    let width = ((work_w * 70) / 100).max(320);
    let height = ((work_h * 50) / 100)
        .max(MulDiv(300, dpi as i32, 96))
        .min(work_h);
    let x = wa.left + (work_w - width) / 2;
    let y = wa.top + (work_h - height) / 2;

    CreateWindowExW(
        WS_EX_RTLREADING | WS_EX_RIGHT,
        VIEWER_CLASS,
        w!("نمایشگر متن راست‌به‌چپ"),
        WS_OVERLAPPEDWINDOW,
        x,
        y,
        width,
        height,
        ptr::null_mut(),
        ptr::null_mut(),
        hinstance,
        ptr::null(),
    )
}

unsafe extern "system" fn viewer_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let hinstance = GetModuleHandleW(ptr::null());
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);

            let edit = CreateWindowExW(
                WS_EX_RTLREADING | WS_EX_RIGHT | WS_EX_LEFTSCROLLBAR,
                w!("RICHEDIT50W"),
                ptr::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | (ES_MULTILINE | ES_AUTOVSCROLL | ES_RIGHT | ES_READONLY) as u32,
                0,
                0,
                rc.right - rc.left,
                rc.bottom - rc.top,
                hwnd,
                ID_EDIT as HMENU,
                hinstance,
                ptr::null(),
            );

            STATE.with(|s| s.theme.refresh());

            if !edit.is_null() {
                STATE.with(|s| s.edit.set(edit));
                SendMessageW(edit, EM_EXLIMITTEXT, 0, 0x7FFF_FFFF);
                SendMessageW(edit, EM_SETEDITSTYLE, SES_BIDI, SES_BIDI as isize);
                enforce_edit_rtl(edit, false);
                // Enable Advanced Typography & Layout for tight Persian shaping and kerning
                SendMessageW(
                    edit,
                    EM_SETTYPOGRAPHYOPTIONS,
                    TO_ADVANCEDTYPOGRAPHY | TO_ADVANCEDLAYOUT,
                    (TO_ADVANCEDTYPOGRAPHY | TO_ADVANCEDLAYOUT) as isize,
                );
                let lang_opts = SendMessageW(edit, EM_GETLANGOPTIONS, 0, 0) as usize;
                SendMessageW(
                    edit,
                    EM_SETLANGOPTIONS,
                    0,
                    ((lang_opts & !IMF_AUTOFONT) | IMF_UIFONTS) as isize,
                );
                // Enable WYSIWYG word-wrap to control width
                SendMessageW(edit, EM_SETTARGETDEVICE, 0, 0);
                SendMessageW(edit, EM_SETEVENTMASK, 0, ENM_REQUESTRESIZE);

                let dpi = GetDpiForWindow(hwnd).max(96);
                let cfg = current_font_config();
                let hfont = create_rtl_font(dpi, &cfg);
                if !hfont.is_null() {
                    STATE.with(|s| s.font.set(hfont));
                    SendMessageW(edit, WM_SETFONT, hfont as WPARAM, 1);
                }

                let bg = STATE.with(|s| s.theme.bg_color());
                SendMessageW(edit, EM_SETBKGNDCOLOR, 0, bg as isize);
            }

            STATE.with(|s| s.theme.apply_to_window(hwnd, edit));
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                let wa = get_target_work_area(if IsWindowVisible(hwnd) != 0 {
                    Some(hwnd)
                } else {
                    None
                });
                let work_h = (wa.bottom - wa.top).max(300);
                mmi.ptMinTrackSize.y = (work_h * 50) / 100;
            }
            0
        }
        WM_SIZE => {
            let edit = STATE.with(|s| s.edit.get());
            if !edit.is_null() {
                let width = (lparam & 0xFFFF) as i32;
                let height = ((lparam >> 16) & 0xFFFF) as i32;
                MoveWindow(edit, 0, 0, width, height, 1);
            }
            0
        }
        WM_NOTIFY => {
            if lparam != 0 {
                let nmhdr = &*(lparam as *const NMHDR);
                if nmhdr.idFrom == ID_EDIT && nmhdr.code == EN_REQUESTRESIZE {
                    let req = &*(lparam as *const ReqResize);
                    let h = req.rc.bottom - req.rc.top;
                    if h > 0 {
                        STATE.with(|s| s.requested_height.set(h));
                    }
                }
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam >> 16) & 0xFFFF) as u32;
            let edit = STATE.with(|s| s.edit.get());
            if !edit.is_null() && new_dpi > 0 {
                let cfg = current_font_config();
                let new_font = create_rtl_font(new_dpi, &cfg);
                if !new_font.is_null() {
                    let old_font = STATE.with(|s| s.font.replace(new_font));
                    SendMessageW(edit, WM_SETFONT, new_font as WPARAM, 1);
                    if !old_font.is_null() {
                        DeleteObject(old_font);
                    }
                }
            }
            let suggested = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            0
        }
        WM_SETTINGCHANGE => {
            if theme::is_immersive_color_set(lparam) {
                theme::flush_menu_themes();
                let (edit, is_dark, bg) = STATE.with(|s| {
                    s.theme.refresh();
                    let edit = s.edit.get();
                    s.theme.apply_to_window(hwnd, edit);
                    (edit, s.theme.is_dark(), s.theme.bg_color())
                });
                if !edit.is_null() {
                    SendMessageW(edit, EM_SETBKGNDCOLOR, 0, bg as isize);
                    let cfg = current_font_config();
                    let cached = STATE.with(|s| {
                        s.last_content
                            .try_borrow()
                            .ok()
                            .and_then(|opt| opt.clone())
                    });
                    if let Some(content) = cached {
                        stream_content_to_edit(edit, &content, is_dark, &cfg);
                    }
                }
            }
            0
        }
        WM_ERASEBKGND => {
            let hdc = wparam as HDC;
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let brush = STATE.with(|s| s.theme.bg_brush());
            FillRect(hdc, &rc, brush);
            1
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            STATE.with(|s| {
                s.hwnd.set(ptr::null_mut());
                s.edit.set(ptr::null_mut());
                let old_font = s.font.replace(ptr::null_mut());
                if !old_font.is_null() {
                    DeleteObject(old_font);
                }
                if let Ok(mut slot) = s.last_content.try_borrow_mut() {
                    *slot = None;
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn richedit_always_enforces_rtl_and_right_align() {
        unsafe {
            assert!(!LoadLibraryW(w!("msftedit.dll")).is_null());
            let hinst = GetModuleHandleW(ptr::null());
            let edit = CreateWindowExW(
                WS_EX_RTLREADING | WS_EX_RIGHT | WS_EX_LEFTSCROLLBAR,
                w!("RICHEDIT50W"),
                ptr::null(),
                (ES_MULTILINE | ES_AUTOVSCROLL | ES_RIGHT | ES_READONLY) as u32,
                0,
                0,
                400,
                200,
                ptr::null_mut(),
                ptr::null_mut(),
                hinst,
                ptr::null(),
            );
            assert!(!edit.is_null());
            SendMessageW(edit, EM_SETEDITSTYLE, SES_BIDI, SES_BIDI as isize);
            enforce_edit_rtl(edit, false);

            let cfg = FontConfig::default();
            let cases = [
                CapturedContent::Plain("English only line\nسلام".encode_utf16().collect()),
                CapturedContent::Html(
                    b"<!--StartFragment--><pre>fn main() {}</pre><!--EndFragment-->".to_vec(),
                ),
                CapturedContent::Rtf(
                    br"{\rtf1\ansi\ltrdoc\pard\ltrpar\ql raw ltr rtf}".to_vec(),
                ),
            ];

            for content in &cases {
                stream_content_to_edit(edit, content, true, &cfg);
                SendMessageW(edit, EM_SETSEL, 0, -1);
                let mut pf: ParaFormat2 = zeroed();
                pf.cb_size = size_of::<ParaFormat2>() as u32;
                SendMessageW(edit, EM_GETPARAFORMAT, 0, &mut pf as *mut ParaFormat2 as isize);
                let effects = pf.w_effects;
                let align = pf.w_alignment;
                assert_ne!(effects & PFE_RTLPARA, 0, "expected PFE_RTLPARA to be set");
                assert_eq!(align, PFA_RIGHT, "expected PFA_RIGHT");
            }

            DestroyWindow(edit);
        }
    }
}
