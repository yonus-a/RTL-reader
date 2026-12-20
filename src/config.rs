use core::mem::{size_of, zeroed};
use core::ptr;

use windows_sys::core::w;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_BOLD,
    FW_NORMAL, LOGFONTW, OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
    REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::WindowsProgramming::MulDiv;
use windows_sys::Win32::UI::Controls::Dialogs::{
    ChooseFontW, CF_FORCEFONTEXIST, CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

const REG_SUBKEY: windows_sys::core::PCWSTR = w!("Software\\RtlReader");
const DEFAULT_FONT_NAME: &str = "Segoe UI";
const DEFAULT_FONT_SIZE: i32 = 13;

#[derive(Clone)]
pub struct FontConfig {
    pub name: String,
    pub size_pt: i32,
    pub bold: bool,
    pub italic: bool,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            name: String::from(DEFAULT_FONT_NAME),
            size_pt: DEFAULT_FONT_SIZE,
            bold: false,
            italic: false,
        }
    }
}

impl FontConfig {
    pub fn load() -> Self {
        let mut cfg = Self::default();
        if let Some(name) = read_reg_string(w!("FontName")) {
            if !name.trim().is_empty() {
                cfg.name = name;
            }
        }
        if let Some(size) = read_reg_dword(w!("FontSize")) {
            cfg.size_pt = (size as i32).clamp(8, 36);
        }
        if let Some(bold) = read_reg_dword(w!("FontBold")) {
            cfg.bold = bold != 0;
        }
        if let Some(italic) = read_reg_dword(w!("FontItalic")) {
            cfg.italic = italic != 0;
        }
        cfg
    }

    pub fn save(&self) {
        unsafe {
            let mut hkey: HKEY = ptr::null_mut();
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                REG_SUBKEY,
                0,
                ptr::null(),
                0,
                KEY_WRITE,
                ptr::null(),
                &mut hkey,
                ptr::null_mut(),
            );
            if status != 0 || hkey.is_null() {
                return;
            }

            let mut wide_name: Vec<u16> = self.name.encode_utf16().take(31).collect();
            wide_name.push(0);
            let name_bytes = core::slice::from_raw_parts(
                wide_name.as_ptr() as *const u8,
                wide_name.len() * size_of::<u16>(),
            );
            RegSetValueExW(
                hkey,
                w!("FontName"),
                0,
                REG_SZ,
                name_bytes.as_ptr(),
                name_bytes.len() as u32,
            );

            write_reg_dword(hkey, w!("FontSize"), self.size_pt as u32);
            write_reg_dword(hkey, w!("FontBold"), u32::from(self.bold));
            write_reg_dword(hkey, w!("FontItalic"), u32::from(self.italic));

            RegCloseKey(hkey);
        }
    }

    pub fn face_name_utf16(&self) -> Vec<u16> {
        let mut v: Vec<u16> = self.name.encode_utf16().take(31).collect();
        v.push(0);
        v
    }
}

pub fn show_font_dialog(owner: HWND, current: &FontConfig) -> Option<FontConfig> {
    unsafe {
        let dpi = GetDpiForSystem().max(96);
        let mut lf: LOGFONTW = zeroed();
        lf.lfHeight = -MulDiv(current.size_pt, dpi as i32, 72);
        lf.lfWeight = if current.bold { FW_BOLD } else { FW_NORMAL } as i32;
        lf.lfItalic = u8::from(current.italic);
        lf.lfCharSet = DEFAULT_CHARSET;
        lf.lfOutPrecision = OUT_DEFAULT_PRECIS;
        lf.lfClipPrecision = CLIP_DEFAULT_PRECIS;
        lf.lfQuality = CLEARTYPE_QUALITY;
        lf.lfPitchAndFamily = DEFAULT_PITCH | FF_DONTCARE;
        for (dst, ch) in lf
            .lfFaceName
            .iter_mut()
            .zip(current.name.encode_utf16().take(31))
        {
            *dst = ch;
        }

        let mut cf: CHOOSEFONTW = zeroed();
        cf.lStructSize = size_of::<CHOOSEFONTW>() as u32;
        cf.hwndOwner = owner;
        cf.lpLogFont = &mut lf;
        cf.iPointSize = current.size_pt * 10;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_FORCEFONTEXIST;

        if ChooseFontW(&mut cf) == 0 {
            return None;
        }

        let len = lf
            .lfFaceName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(lf.lfFaceName.len());
        let name = String::from_utf16_lossy(&lf.lfFaceName[..len]);
        let size_pt = ((cf.iPointSize + 5) / 10).clamp(8, 36);

        Some(FontConfig {
            name: if name.is_empty() {
                current.name.clone()
            } else {
                name
            },
            size_pt,
            bold: lf.lfWeight >= FW_BOLD as i32,
            italic: lf.lfItalic != 0,
        })
    }
}

unsafe fn write_reg_dword(hkey: HKEY, name: windows_sys::core::PCWSTR, val: u32) {
    RegSetValueExW(
        hkey,
        name,
        0,
        REG_DWORD,
        &val as *const u32 as *const u8,
        size_of::<u32>() as u32,
    );
}

fn read_reg_dword(name: windows_sys::core::PCWSTR) -> Option<u32> {
    let mut value: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            REG_SUBKEY,
            name,
            RRF_RT_REG_DWORD,
            ptr::null_mut(),
            &mut value as *mut u32 as *mut _,
            &mut size,
        )
    };
    (status == 0).then_some(value)
}

fn read_reg_string(name: windows_sys::core::PCWSTR) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut size: u32 = (buf.len() * size_of::<u16>()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            REG_SUBKEY,
            name,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

