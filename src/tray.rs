use core::mem::{size_of, zeroed};
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering};

use windows_sys::core::w;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, MB_ICONERROR, MB_OK,
    MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU,
    WM_HOTKEY, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSEXW,
};

use crate::{clipboard, theme, viewer};

const TRAY_CLASS: windows_sys::core::PCWSTR = w!("RtlReaderTrayClass");
const HOTKEY_ID: i32 = 1;
const TRAY_UID: u32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const ID_TRAY_FONT: usize = 1000;
const ID_TRAY_EXIT: usize = 1001;

static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub struct TrayHandle {
    hwnd: HWND,
}

impl TrayHandle {
    pub fn create() -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(ptr::null());
            WM_TASKBAR_CREATED.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );

            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(tray_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: ptr::null_mut(),
                hCursor: ptr::null_mut(),
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: TRAY_CLASS,
                hIconSm: ptr::null_mut(),
            };
            if RegisterClassExW(&wc) == 0 {
                return None;
            }

            let hwnd = CreateWindowExW(
                0,
                TRAY_CLASS,
                w!("RTL Reader Tray"),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }

            if RegisterHotKey(
                hwnd,
                HOTKEY_ID,
                MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                b'A' as u32,
            ) == 0
            {
                MessageBoxW(
                    ptr::null_mut(),
                    w!("امکان ثبت کلید میانبر Ctrl+Shift+A وجود ندارد. ممکن است برنامه دیگری از آن استفاده کند."),
                    w!("RTL Reader"),
                    MB_OK | MB_ICONERROR,
                );
                DestroyWindow(hwnd);
                return None;
            }

            add_tray_icon(hwnd);
            Some(Self { hwnd })
        }
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY_ID);
            remove_tray_icon(self.hwnd);
            DestroyWindow(self.hwnd);
        }
    }
}

unsafe fn make_tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = crate::load_app_icon(true);
    let tip = "RTL Reader (Ctrl+Shift+A)";
    for (dst, ch) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = ch;
    }
    nid
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let nid = make_tray_data(hwnd);
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_UID;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_FONT, w!("Font..."));
    AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_EXIT, w!("Exit"));
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        ptr::null(),
    );
    PostMessageW(hwnd, 0, 0, 0);
    DestroyMenu(hmenu);

    if cmd == ID_TRAY_FONT as i32 {
        viewer::open_font_dialog(hwnd);
    } else if cmd == ID_TRAY_EXIT as i32 {
        viewer::close_if_open();
        PostQuitMessage(0);
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_msg = WM_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        add_tray_icon(hwnd);
        return 0;
    }

    match msg {
        WM_HOTKEY if wparam as i32 == HOTKEY_ID => {
            if let Some(content) = clipboard::capture_selected_content(hwnd) {
                viewer::show_with_content(content);
            }
            0
        }
        WM_TRAYICON => {
            let event = lparam as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_SETTINGCHANGE => {
            if theme::is_immersive_color_set(lparam) {
                theme::flush_menu_themes();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

