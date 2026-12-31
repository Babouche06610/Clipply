//! Reading and writing the Windows clipboard.
use crate::store::{Content, Store};

/// Number Windows gives to the present content of the clipboard: it changes with every copy.
pub fn sequence() -> u32 {
    #[cfg(windows)]
    return unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    #[cfg(not(windows))]
    0
}
/// Longest text kept, in bytes: a copied 200 MB log would slow every later save down.
const LONGEST: usize = 4 << 20;

/// Reads the clipboard if it changed since last time. Returns new content or None.
#[cfg(windows)]
pub fn read_clipboard(last_seq: &mut u32, keep_images: bool) -> Option<Content> {
    use windows::core::w;
    use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
    let seq = sequence();
    if seq == *last_seq {
        return None;
    }
    *last_seq = seq;
    // Apps flag secrets (password managers) with these formats: never record them.
    unsafe {
        let excl = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let hist = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        let cloud = RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"));
        if IsClipboardFormatAvailable(excl).is_ok() || dword_format_is_zero(hist) || dword_format_is_zero(cloud) {
            return None;
        }
    }
    let mut cb = arboard::Clipboard::new().ok()?;
    let mut text = cb.get_text();
    for _ in 0..8 {
        // another program is still using the clipboard: wait for it rather than lose the copy
        if !matches!(text, Err(arboard::Error::ClipboardOccupied)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        text = cb.get_text();
    }
    if let Ok(t) = text {
        if !t.trim().is_empty() {
            return (t.len() <= LONGEST).then_some(Content::Text(t));
        }
    }
    if keep_images {
        if let Ok(img) = cb.get_image() {
            return Some(Content::Image { width: img.width as u32, height: img.height as u32, rgba: Some(img.bytes.into_owned()), hash: 0 });
        }
    }
    None
}

/// True when a DWORD clipboard format is present and set to 0 ("don't keep this").
/// Present but unreadable counts as a no: a password must never be kept by accident.
#[cfg(windows)]
fn dword_format_is_zero(fmt: u32) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        if IsClipboardFormatAvailable(fmt).is_err() {
            return false;
        }
        if !(0..10).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            OpenClipboard(None).is_ok()
        }) {
            return true;
        }
        let mut zero = true;
        if let Ok(h) = GetClipboardData(fmt) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u32;
            if !p.is_null() {
                zero = *p == 0;
                let _ = GlobalUnlock(g);
            }
            let _: HANDLE = h;
        }
        let _ = CloseClipboard();
        zero
    }
}

#[cfg(not(windows))]
pub fn read_clipboard(_last_seq: &mut u32, _keep_images: bool) -> Option<Content> {
    None
}

#[cfg(windows)]
pub fn write_clipboard(st: &Store, id: u64) -> bool {
    let Some(it) = st.items.iter().find(|i| i.id == id) else { return false };
    let Ok(mut cb) = arboard::Clipboard::new() else { return false };
    match &it.content {
        Content::Text(t) => cb.set_text(t.clone()).is_ok(),
        Content::Image { .. } => match image::open(st.image_path(id)) {
            Ok(im) => {
                let im = im.to_rgba8();
                cb.set_image(arboard::ImageData { width: im.width() as usize, height: im.height() as usize, bytes: std::borrow::Cow::Owned(im.into_raw()) }).is_ok()
            }
            Err(_) => false,
        },
    }
}

#[cfg(not(windows))]
pub fn write_clipboard(_st: &Store, _id: u64) -> bool {
    true
}

