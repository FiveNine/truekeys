//! Windows: the window's fonts come from the system instead of egui's built-in ones, which the exe
//! would otherwise carry: a few MB of font data whose bytes happen to match generic YARA rules some
//! scan bots run (digit runs, `:9530/`). Elsewhere egui's own are used.
//!
//! Each face is asked of GDI by name (`GetFontData`: the font file's bytes), which also works under
//! Wine, whose fonts aren't files in `C:\windows\Fonts`; then the usual files there.

#![cfg(windows)]

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// (GDI face name, file in %WINDIR%\Fonts); the first of each list that loads is used.
const TEXT: &[(&str, &str)] = &[("Segoe UI", "segoeui.ttf"), ("Tahoma", "tahoma.ttf"), ("Arial", "arial.ttf"), ("Verdana", "verdana.ttf")];
const SYMBOLS: &[(&str, &str)] = &[("Segoe UI Symbol", "seguisym.ttf")];
const MONO: &[(&str, &str)] = &[("Consolas", "consola.ttf"), ("Courier New", "cour.ttf"), ("Lucida Console", "lucon.ttf")];

mod gdi {
    use core::ffi::c_void;
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        pub fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
        pub fn DeleteDC(dc: *mut c_void) -> i32;
        #[allow(clippy::too_many_arguments)]
        pub fn CreateFontW(
            height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32,
            charset: u32, out_precision: u32, clip_precision: u32, quality: u32, pitch_family: u32, face: *const u16,
        ) -> *mut c_void;
        pub fn SelectObject(dc: *mut c_void, object: *mut c_void) -> *mut c_void;
        pub fn DeleteObject(object: *mut c_void) -> i32;
        pub fn GetFontData(dc: *mut c_void, table: u32, offset: u32, buffer: *mut c_void, size: u32) -> u32;
        pub fn GetTextFaceW(dc: *mut c_void, count: i32, face: *mut u16) -> i32;
    }
}

/// The font file GDI has for `face`, if it has that face (not a substitute) as a single font file.
fn from_gdi(face: &str) -> Option<Vec<u8>> {
    const GDI_ERROR: u32 = u32::MAX;
    let wide: Vec<u16> = face.encode_utf16().chain([0]).collect();
    // SAFETY: documented GDI calls on a memory DC; every object made here is released here.
    unsafe {
        let dc = gdi::CreateCompatibleDC(core::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let font = gdi::CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, wide.as_ptr());
        let mut out = None;
        if !font.is_null() {
            let old = gdi::SelectObject(dc, font);
            let mut got = [0u16; 64];
            let n = gdi::GetTextFaceW(dc, got.len() as i32, got.as_mut_ptr());
            let same = n > 0 && String::from_utf16_lossy(&got[..(n as usize).saturating_sub(1)]).eq_ignore_ascii_case(face);
            let size = gdi::GetFontData(dc, 0, 0, core::ptr::null_mut(), 0);
            if same && size != GDI_ERROR && size > 0 {
                let mut buf = vec![0u8; size as usize];
                if gdi::GetFontData(dc, 0, 0, buf.as_mut_ptr().cast(), size) == size {
                    out = Some(buf);
                }
            }
            gdi::SelectObject(dc, old);
            gdi::DeleteObject(font);
        }
        gdi::DeleteDC(dc);
        out
    }
}

fn fonts_dir() -> PathBuf {
    let windows = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")).unwrap_or_else(|| "C:\\Windows".into());
    PathBuf::from(windows).join("Fonts")
}

/// The fonts for the window, or an error saying none were found.
pub fn system() -> Result<FontDefinitions, String> {
    let dir = fonts_dir();
    let mut defs = FontDefinitions::empty();
    let mut load = |list: &[(&str, &str)]| -> Option<String> {
        list.iter().find_map(|&(face, file)| {
            let bytes = from_gdi(face).or_else(|| std::fs::read(dir.join(file)).ok())?;
            defs.font_data.insert(face.to_string(), Arc::new(FontData::from_owned(bytes)));
            Some(face.to_string())
        })
    };
    let text = load(TEXT).ok_or_else(|| {
        format!("no usable font (looked for {})", TEXT.iter().map(|(face, _)| *face).collect::<Vec<_>>().join(", "))
    })?;
    let symbols = load(SYMBOLS);
    let mono = load(MONO);
    // Read the CJK font locally (face 0 of a Windows TTC); never redistribute it.
    let cjk = ["msyh.ttc", "msyh.ttf", "simsun.ttc", "simhei.ttf"].iter().find_map(|file| {
        let bytes = std::fs::read(dir.join(file)).ok()?;
        let name = format!("Chinese: {file}");
        defs.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        Some(name)
    });
    let mut proportional = vec![text.clone()];
    proportional.extend(cjk.clone());
    proportional.extend(symbols.clone());
    let mut monospace: Vec<String> = mono.into_iter().collect();
    monospace.push(text);
    monospace.extend(cjk);
    monospace.extend(symbols);
    defs.families.insert(FontFamily::Proportional, proportional);
    defs.families.insert(FontFamily::Monospace, monospace);
    Ok(defs)
}

/// Installs the system fonts, or says why the window can't show text.
pub fn install(ctx: &egui::Context) -> Result<(), String> {
    ctx.set_fonts(system()?);
    Ok(())
}
