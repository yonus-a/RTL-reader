#![windows_subsystem = "windows"]

mod clipboard;
mod config;
mod md;
mod rtf;
mod theme;
mod tray;
mod viewer;

use core::mem::{size_of, zeroed};
use core::ptr;

use windows_sys::core::{w, PCWSTR};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetSystemMetrics, LoadIconW, LoadImageW, TranslateMessage,
    HICON, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, MSG, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON,
};

pub fn load_app_icon(small: bool) -> HICON {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let (cx_id, cy_id) = if small {
            (SM_CXSMICON, SM_CYSMICON)
        } else {
            (SM_CXICON, SM_CYICON)
        };
        let icon = LoadImageW(
            hinst,
            1usize as PCWSTR,
            IMAGE_ICON,
            GetSystemMetrics(cx_id),
            GetSystemMetrics(cy_id),
            LR_SHARED,
        );
        if !icon.is_null() {
            icon
        } else {
            LoadIconW(ptr::null_mut(), IDI_APPLICATION)
        }
    }
}

struct SingleInstanceMutex(HANDLE);

impl SingleInstanceMutex {
    fn acquire() -> Option<Self> {
        unsafe {
            let handle = CreateMutexW(ptr::null(), 0, w!("Local\\PersianRtlReaderMutex_9A4F"));
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self(handle))
        }
    }
}

impl Drop for SingleInstanceMutex {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn main() {
    let Some(_mutex) = SingleInstanceMutex::acquire() else {
        return;
    };

    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);
    }

    theme::enable_system_menu_theme();

    if !viewer::register_class() {
        return;
    }

    let Some(_tray) = tray::TrayHandle::create() else {
        return;
    };

    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if viewer::handle_message(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    viewer::close_if_open();
}
