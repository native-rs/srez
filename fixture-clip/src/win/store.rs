use super::wide_path;
use bincode::Options;
use rust_clipboard::{History, MAX_HISTORY};
use std::fs::{File, create_dir_all, metadata, read};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::slice;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const HEADER: &[u8] = b"BUFFER01";
const LIMIT: u64 = (MAX_HISTORY * 3) as u64;

pub fn directory() -> PathBuf {
    if let Some(dir) = std::env::var_os("BUFFER_TEST_DIR") {
        return PathBuf::from(dir);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Buffer")
}

pub fn load_position() -> Option<(i32, i32)> {
    let path = directory().join("window-position");
    if metadata(&path).ok()?.len() > 80 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let (x, y) = text.trim().split_once(' ')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

pub fn save_position(x: i32, y: i32) -> io::Result<()> {
    let directory = directory();
    create_dir_all(&directory)?;
    std::fs::write(directory.join("window-position"), format!("{x} {y}"))
}

fn serde_options() -> impl Options {
    bincode::DefaultOptions::new()
        .with_limit(LIMIT)
        .reject_trailing_bytes()
}

pub fn load(path: &Path) -> io::Result<History> {
    let len = match metadata(path) {
        Ok(info) => info.len(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(History::default()),
        Err(err) => return Err(err),
    };
    if len > LIMIT + 4096 {
        return Err(io::Error::other("invalid history size"));
    }
    let file = read(path)?;
    let blob = file
        .strip_prefix(HEADER)
        .ok_or_else(|| io::Error::other("invalid history format"))?;
    let payload = protected(blob, false)?;
    serde_options()
        .deserialize(&payload)
        .map_err(io::Error::other)
}

pub fn save(path: &Path, history: &History) -> io::Result<()> {
    let payload = serde_options()
        .serialize(history)
        .map_err(io::Error::other)?;
    let blob = protected(&payload, true)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing parent"))?;
    create_dir_all(parent)?;
    let temp = path.with_extension("tmp");
    {
        let mut file = File::create(&temp)?;
        file.write_all(HEADER)?;
        file.write_all(&blob)?;
        file.sync_all()?;
    }
    if unsafe {
        MoveFileExW(
            wide_path(&temp).as_ptr(),
            wide_path(path).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub struct Writer {
    sender: Option<Sender<History>>,
    worker: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(path: PathBuf, report: impl Fn(bool) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel::<History>();
        let worker = thread::spawn(move || {
            while let Ok(first) = receiver.recv() {
                let history = receiver.try_iter().last().unwrap_or(first);
                report(save(&path, &history).is_ok());
            }
        });
        Self {
            sender: Some(sender),
            worker: Some(worker),
        }
    }
    pub fn submit(&self, history: &History) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(history.clone());
        }
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn protected(input: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                windows_sys::w!("Buffer"),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_clipboard::{Format, Kind, Payload};

    #[test]
    fn encrypted_roundtrip_does_not_store_plaintext() {
        let dir = std::env::temp_dir().join(format!("buffer-test-{}", std::process::id()));
        let path = dir.join("history.dat");
        let text = "This is only sample data from the test.";
        let mut history = History::default();
        history.record(Payload(vec![Format {
            kind: Kind::Text,
            bytes: text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect(),
        }]));
        save(&path, &history).unwrap();
        assert_eq!(load(&path).unwrap().entries[0].label, text);
        let disk = read(&path).unwrap();
        assert!(
            !disk
                .windows(text.len())
                .any(|bytes| bytes == text.as_bytes())
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[test]
fn captured_screen_is_encrypted_and_readable(){
 use rust_clipboard::Kind;
 let file=std::env::var_os("NATIVE_TEST_HISTORY").unwrap();
 let p=Path::new(&file);
 let h=load(p).unwrap();
 let expected=std::env::var("NATIVE_TEST_WIDTH").unwrap().parse::<i32>().unwrap();
 let expected_height=std::env::var("NATIVE_TEST_HEIGHT").unwrap().parse::<i32>().unwrap();
 let images=h.entries.iter().filter(|e|e.payload.format(Kind::Dib).or_else(||e.payload.format(Kind::DibV5)).is_some_and(|b|b.len()>12&&i32::from_le_bytes(b[4..8].try_into().unwrap())==expected&&i32::from_le_bytes(b[8..12].try_into().unwrap()).abs()==expected_height)).count();
 assert_eq!(images,1);
 assert!(read(p).unwrap().starts_with(b"BUFFER01"));
}
