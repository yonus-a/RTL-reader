use core::cell::Cell;
use core::mem::size_of;
use core::ptr;

use windows_sys::core::{w, BOOL, PCSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, GetSysColor, GetSysColorBrush, InvalidateRect, COLOR_WINDOW,
    HBRUSH,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Controls::SetWindowTheme;

// Windows 11 Notepad-inspired dark background (COLORREF is 0x00BBGGRR)
const DARK_BG_COLOR: u32 = 0x00202020;
// Fallback DWM attribute ID for older Windows 10 builds (< 20H1)
const DWMWA_USE_IMMERSIVE_DARK_MODE_LEGACY: u32 = 19;

pub fn is_system_dark_mode() -> bool {
    let mut value: u32 = 1;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    };
    status == 0 && value == 0
}

pub fn enable_system_menu_theme() {
    unsafe {
        let uxtheme = LoadLibraryW(w!("uxtheme.dll"));
        if uxtheme.is_null() {
            return;
        }
        // Ordinal 135: SetPreferredAppMode(AllowDark = 1) / AllowDarkModeForApp(TRUE = 1)
        if let Some(proc) = GetProcAddress(uxtheme, 135usize as PCSTR) {
            let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 =
                core::mem::transmute(proc);
            set_preferred_app_mode(1);
        }
        flush_menu_themes();
    }
}

pub fn flush_menu_themes() {
    unsafe {
        let uxtheme = GetModuleHandleW(w!("uxtheme.dll"));
        if uxtheme.is_null() {
            return;
        }
        // Ordinal 136: FlushMenuThemes()
        if let Some(proc) = GetProcAddress(uxtheme, 136usize as PCSTR) {
            let flush: unsafe extern "system" fn() = core::mem::transmute(proc);
            flush();
        }
    }
}

pub fn is_immersive_color_set(lparam: LPARAM) -> bool {
    if lparam == 0 {
        return false;
    }
    const TARGET: &[u16] = &[
        b'I' as u16, b'm' as u16, b'm' as u16, b'e' as u16, b'r' as u16, b's' as u16, b'i' as u16,
        b'v' as u16, b'e' as u16, b'C' as u16, b'o' as u16, b'l' as u16, b'o' as u16, b'r' as u16,
        b'S' as u16, b'e' as u16, b't' as u16, 0,
    ];
    let ptr = lparam as *const u16;
    unsafe {
        for (i, &expected) in TARGET.iter().enumerate() {
            if *ptr.add(i) != expected {
                return false;
            }
        }
    }
    true
}

pub struct ThemeState {
    dark: Cell<bool>,
    dark_brush: Cell<HBRUSH>,
}

impl ThemeState {
    pub const fn new() -> Self {
        Self {
            dark: Cell::new(false),
            dark_brush: Cell::new(ptr::null_mut()),
        }
    }

    pub fn refresh(&self) {
        let is_dark = is_system_dark_mode();
        self.dark.set(is_dark);
        if is_dark && self.dark_brush.get().is_null() {
            let brush = unsafe { CreateSolidBrush(DARK_BG_COLOR) };
            self.dark_brush.set(brush);
        }
    }

    pub fn is_dark(&self) -> bool {
        self.dark.get()
    }

    pub fn bg_color(&self) -> u32 {
        if self.dark.get() {
            DARK_BG_COLOR
        } else {
            unsafe { GetSysColor(COLOR_WINDOW) }
        }
    }

    pub fn bg_brush(&self) -> HBRUSH {
        if self.dark.get() {
            let brush = self.dark_brush.get();
            if !brush.is_null() {
                return brush;
            }
        }
        unsafe { GetSysColorBrush(COLOR_WINDOW) }
    }

    pub fn apply_to_window(&self, viewer: HWND, edit: HWND) {
        let dark_val: BOOL = if self.dark.get() { 1 } else { 0 };
        unsafe {
            let hr = DwmSetWindowAttribute(
                viewer,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark_val as *const BOOL as *const _,
                size_of::<BOOL>() as u32,
            );
            if hr < 0 {
                DwmSetWindowAttribute(
                    viewer,
                    DWMWA_USE_IMMERSIVE_DARK_MODE_LEGACY,
                    &dark_val as *const BOOL as *const _,
                    size_of::<BOOL>() as u32,
                );
            }

            if !edit.is_null() {
                let theme_name = if self.dark.get() {
                    w!("DarkMode_Explorer")
                } else {
                    w!("Explorer")
                };
                SetWindowTheme(edit, theme_name, ptr::null());
                InvalidateRect(edit, ptr::null(), 1);
            }
            InvalidateRect(viewer, ptr::null(), 1);
        }
    }

    pub fn cleanup(&self) {
        let brush = self.dark_brush.replace(ptr::null_mut());
        if !brush.is_null() {
            unsafe { DeleteObject(brush) };
        }
    }
}

