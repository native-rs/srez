use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageEncoder;
use rust_clipboard::{Format, Kind, MAX_ENTRY, Payload};
use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::slice;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

#[derive(Clone, Copy)]
pub struct Formats {
    html: u32,
    rtf: u32,
    png: u32,
    preferred_drop: u32,
    our_copy: u32,
    exclude: u32,
    include_history: u32,
    cloud: u32,
}

impl Formats {
    pub fn register() -> Self {
        let reg = |name| unsafe { RegisterClipboardFormatW(name) };
        Self {
            html: reg(windows_sys::w!("HTML Format")),
            rtf: reg(windows_sys::w!("Rich Text Format")),
            png: reg(windows_sys::w!("PNG")),
            preferred_drop: reg(windows_sys::w!("Preferred DropEffect")),
            our_copy: reg(windows_sys::w!("Buffer.Restored")),
            exclude: reg(windows_sys::w!(
                "ExcludeClipboardContentFromMonitorProcessing"
            )),
            include_history: reg(windows_sys::w!("CanIncludeInClipboardHistory")),
            cloud: reg(windows_sys::w!("CanUploadToCloudClipboard")),
        }
    }

    fn known(self) -> [(Kind, u32); 7] {
        [
            (Kind::Text, 13),
            (Kind::Files, 15),
            (Kind::Png, self.png),
            (Kind::DibV5, 17),
            (Kind::Dib, 8),
            (Kind::Html, self.html),
            (Kind::Rtf, self.rtf),
        ]
    }

    pub fn read(self, window: HWND) -> Result<Option<Payload>, ()> {
        let _guard = Clipboard::open(window)?;
        if available(self.our_copy)
            || available(self.exclude)
            || read_format(self.include_history, 4).is_some_and(|b| b == [0, 0, 0, 0])
        {
            return Ok(None);
        }
        let mut formats = Vec::new();
        let mut bytes_remaining = MAX_ENTRY;
        let has_image = available(self.png) || available(17) || available(8);
        let has_files = available(15);
        for (kind, id) in self.known() {
            if matches!(kind, Kind::Dib | Kind::DibV5)
                && formats
                    .iter()
                    .any(|f: &Format| matches!(f.kind, Kind::Dib | Kind::DibV5))
            {
                continue;
            }
            if matches!(kind, Kind::Html | Kind::Rtf) && (has_image || has_files) {
                continue;
            }
            let Some(mut bytes) = read_format(id, bytes_remaining) else {
                continue;
            };
            if kind == Kind::Text {
                let Some(end) = bytes.chunks_exact(2).position(|p| p == [0, 0]) else {
                    continue;
                };
                if end == 0 {
                    continue;
                }
                bytes.truncate((end + 1) * 2);
            }
            bytes_remaining -= bytes.len();
            formats.push(Format { kind, bytes });
        }
        Ok((!formats.is_empty()).then_some(Payload(formats)))
    }

    pub fn write(self, window: HWND, payload: &Payload, plain: bool) -> Result<(), ()> {
        let mut data = Vec::new();
        let known = self.known();
        for format in &payload.0 {
            if plain && format.kind != Kind::Text {
                continue;
            }
            let Some((_, id)) = known.iter().find(|(kind, _)| *kind == format.kind) else {
                continue;
            };
            if *id != 0 {
                data.push((*id, Memory::new(&format.bytes)?));
            }
        }
        if data.is_empty() {
            return Err(());
        }
        if payload.format(Kind::Files).is_some() && !plain && self.preferred_drop != 0 {
            // Restored files are always copies. A stale Explorer Cut must never become Move.
            data.push((self.preferred_drop, Memory::new(&1u32.to_le_bytes())?));
        }
        let mut markers = Vec::new();
        for (id, value) in [
            (self.our_copy, 1u32),
            (self.cloud, 0),
            (self.include_history, 0),
        ] {
            if id != 0 {
                markers.push((id, Memory::new(&value.to_le_bytes())?));
            }
        }
        let _guard = Clipboard::open(window)?;
        if unsafe { EmptyClipboard() } == 0 {
            return Err(());
        }
        let mut wrote = false;
        for (id, memory) in markers.into_iter().chain(data) {
            if memory.publish(id)
                && id != self.our_copy
                && id != self.cloud
                && id != self.include_history
                && id != self.preferred_drop
            {
                wrote = true;
            }
        }
        if wrote { Ok(()) } else { Err(()) }
    }
}

fn available(id: u32) -> bool {
    id != 0 && unsafe { IsClipboardFormatAvailable(id) } != 0
}

fn read_format(id: u32, limit: usize) -> Option<Vec<u8>> {
    if !available(id) {
        return None;
    }
    unsafe {
        let memory = GetClipboardData(id);
        if memory.is_null() {
            return None;
        }
        let len = GlobalSize(memory);
        if len == 0 || len > limit {
            return None;
        }
        let ptr = GlobalLock(memory).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let bytes = slice::from_raw_parts(ptr, len).to_vec();
        GlobalUnlock(memory);
        Some(bytes)
    }
}

struct Clipboard;
impl Clipboard {
    fn open(owner: HWND) -> Result<Self, ()> {
        if unsafe { OpenClipboard(owner) } != 0 {
            Ok(Self)
        } else {
            Err(())
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

struct Memory(HANDLE);
impl Memory {
    fn new(data: &[u8]) -> Result<Self, ()> {
        unsafe {
            let allocation = Self(GlobalAlloc(GMEM_MOVEABLE, data.len()));
            if allocation.0.is_null() {
                return Err(());
            }
            let dest = GlobalLock(allocation.0).cast::<u8>();
            if dest.is_null() {
                return Err(());
            }
            copy_nonoverlapping(data.as_ptr(), dest, data.len());
            GlobalUnlock(allocation.0);
            Ok(allocation)
        }
    }
    fn publish(mut self, format: u32) -> bool {
        unsafe {
            if SetClipboardData(format, self.0).is_null() {
                return false;
            }
            self.0 = null_mut();
            true
        }
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

pub struct Preview {
    pub data: String,
}

pub fn preview(payload: &Payload) -> Option<Preview> {
    let image = if let Some(data) = payload.format(Kind::Png) {
        decode_image(data, image::ImageFormat::Png)
    } else {
        None
    }
    .or_else(|| {
        let dib = payload
            .format(Kind::DibV5)
            .or_else(|| payload.format(Kind::Dib))?;
        let header = u32::from_le_bytes(dib.get(..4)?.try_into().ok()?) as usize;
        if header < 40 || header > dib.len() {
            return None;
        }
        let depth = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
        let method = u32::from_le_bytes(dib.get(16..20)?.try_into().ok()?);
        let colors = u32::from_le_bytes(dib.get(32..36)?.try_into().ok()?);
        let palette = if colors > 0 {
            colors
        } else if depth <= 8 {
            1 << depth
        } else {
            0
        };
        let masks = if header == 40 && method == 3 {
            12
        } else if header == 40 && method == 6 {
            16
        } else {
            0
        };
        let offset = 14usize
            .checked_add(header)?
            .checked_add(palette as usize * size_of::<u32>())?
            .checked_add(masks)?;
        if offset > 14 + dib.len() {
            return None;
        }
        let mut bmp = Vec::with_capacity(14 + dib.len());
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&(offset as u32).to_le_bytes());
        bmp.extend_from_slice(dib);
        decode_image(&bmp, image::ImageFormat::Bmp)
    })?;
    let thumb = image.thumbnail(204, 132).to_rgba8();
    let mut encoded = Vec::new();
    image::codecs::png::PngEncoder::new(&mut encoded)
        .write_image(
            &thumb,
            thumb.width(),
            thumb.height(),
            image::ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(Preview {
        data: format!("data:image/png;base64,{}", STANDARD.encode(encoded)),
    })
}

fn decode_image(data: &[u8], format: image::ImageFormat) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}
