use base64::Engine;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::{Arc, RwLock};
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

pub struct IconCache {
    map: Arc<RwLock<HashMap<String, Option<String>>>>,
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            map: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn get_batch(&self, paths: &[String]) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();

        if let Ok(r) = self.map.read() {
            for p in paths {
                if let Some(cached) = r.get(p) {
                    if let Some(uri) = cached {
                        out.insert(p.clone(), uri.clone());
                    }
                } else {
                    missing.push(p.clone());
                }
            }
        }

        if missing.is_empty() {
            return out;
        }

        unsafe {
            let _ = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        }

        let mut newly_extracted: Vec<(String, Option<String>)> = Vec::with_capacity(missing.len());
        for p in missing {
            let uri = if let Some(app_id) = p.strip_prefix("uwp:") {
                extract_uwp_icon_png_data_uri(app_id)
            } else {
                extract_icon_png_data_uri(&p)
            };
            if let Some(ref u) = uri {
                out.insert(p.clone(), u.clone());
            }
            newly_extracted.push((p, uri));
        }

        if let Ok(mut w) = self.map.write() {
            for (p, uri) in newly_extracted {
                w.insert(p, uri);
            }
        }

        out
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn encode_rgba_to_data_uri(width: u32, height: u32, rgba: &[u8]) -> Option<String> {
    let mut png_bytes = Vec::with_capacity((width * height * 2) as usize);
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{}", b64))
}

fn extract_uwp_icon_png_data_uri(app_id: &str) -> Option<String> {
    let parsing = format!("shell:AppsFolder\\{}", app_id);
    let wide = to_wide(&parsing);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbmp = factory
            .GetImage(SIZE { cx: 64, cy: 64 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .or_else(|_| factory.GetImage(SIZE { cx: 64, cy: 64 }, SIIGBF_BIGGERSIZEOK))
            .ok()?;

        let raw_bmp = hbmp.0 as *mut core::ffi::c_void;
        if raw_bmp.is_null() {
            return None;
        }
        let rgba_res = hbitmap_to_rgba(raw_bmp, null_mut());
        DeleteObject(raw_bmp);

        let (w, h, rgba) = rgba_res?;
        encode_rgba_to_data_uri(w, h, &rgba)
    }
}

fn extract_icon_png_data_uri(path: &str) -> Option<String> {
    let wide = to_wide(path);
    unsafe {
        let mut shfi: SHFILEINFOW = zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.is_null() {
            return None;
        }

        let hicon = shfi.hIcon;
        let rgba_result = hicon_to_rgba(hicon);
        DestroyIcon(hicon);

        let (width, height, rgba) = rgba_result?;
        encode_rgba_to_data_uri(width, height, &rgba)
    }
}

unsafe fn hicon_to_rgba(hicon: *mut core::ffi::c_void) -> Option<(u32, u32, Vec<u8>)> {
    let mut info: ICONINFO = zeroed();
    if GetIconInfo(hicon, &mut info) == 0 {
        return None;
    }

    let hbm_color = info.hbmColor;
    let hbm_mask = info.hbmMask;

    let result = if !hbm_color.is_null() {
        hbitmap_to_rgba(hbm_color, hbm_mask)
    } else {
        None
    };

    if !hbm_color.is_null() {
        DeleteObject(hbm_color);
    }
    if !hbm_mask.is_null() {
        DeleteObject(hbm_mask);
    }

    result
}

unsafe fn hbitmap_to_rgba(
    hbm_color: *mut core::ffi::c_void,
    hbm_mask: *mut core::ffi::c_void,
) -> Option<(u32, u32, Vec<u8>)> {
    let mut bmp: BITMAP = zeroed();
    if GetObjectW(
        hbm_color,
        size_of::<BITMAP>() as i32,
        &mut bmp as *mut BITMAP as *mut core::ffi::c_void,
    ) == 0
    {
        return None;
    }

    let w = bmp.bmWidth.unsigned_abs();
    let h = bmp.bmHeight.unsigned_abs();
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None;
    }

    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: -(h as i32), // top-down
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let hdc = GetDC(null_mut());
    if hdc.is_null() {
        return None;
    }

    let lines = GetDIBits(
        hdc,
        hbm_color,
        0,
        h,
        pixels.as_mut_ptr() as *mut core::ffi::c_void,
        &mut bmi,
        DIB_RGB_COLORS,
    );

    let mut has_alpha = false;
    for chunk in pixels.chunks_exact_mut(4) {
        chunk.swap(0, 2); // BGRA -> RGBA
        if chunk[3] != 0 {
            has_alpha = true;
        }
    }

    if !has_alpha && !hbm_mask.is_null() {
        let mut mask_pixels = vec![0u8; (w * h * 4) as usize];
        let mask_lines = GetDIBits(
            hdc,
            hbm_mask,
            0,
            h,
            mask_pixels.as_mut_ptr() as *mut core::ffi::c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if mask_lines > 0 {
            for (px, mk) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                px[3] = if mk[0] == 0 { 255 } else { 0 };
            }
        } else {
            for px in pixels.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    } else if !has_alpha {
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }

    ReleaseDC(null_mut(), hdc);

    if lines == 0 {
        return None;
    }
    Some((w, h, pixels))
}
