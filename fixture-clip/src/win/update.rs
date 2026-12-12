use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};
use tempfile::NamedTempFile;
use ureq::{
    Agent,
    http::{StatusCode, Uri, header},
    tls::{RootCerts, TlsConfig, TlsProvider},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

const REPO: &str = "native-rs/clip";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_INSTALLER: u64 = 64 * 1024 * 1024;
const MAX_METADATA: u64 = 1024 * 1024;
const UPDATE_PREFIX: &str = "Buffer-Update-";
pub const INTERVAL_MS: u32 = 6 * 60 * 60 * 1000;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Package {
    version: Version,
    name: String,
    digest: [u8; 32],
    size: u64,
}

#[derive(Serialize)]
pub struct Interface {
    pub label: String,
    pub version: &'static str,
    pub ready: bool,
    pub busy: bool,
}

enum Phase {
    AwaitingCheck,
    Checking,
    Current,
    CheckFailed,
    Available(Package),
    Downloading(Package),
    DownloadFailed(Package),
}

enum Event {
    Checked(Result<Option<Package>, ()>),
    Downloaded(Result<NamedTempFile, ()>),
}

pub struct Updater {
    phase: Phase,
    window: usize,
    directory: PathBuf,
    input: Sender<Event>,
    output: Receiver<Event>,
    announced: Option<Version>,
}

pub enum Outcome {
    Changed,
    Available(String),
    Installing,
}

impl Updater {
    pub fn new(window: HWND, data: &Path) -> Self {
        let (input, output) = mpsc::channel();
        Self {
            phase: Phase::AwaitingCheck,
            window: window as usize,
            directory: data.join("updates"),
            input,
            output,
            announced: None,
        }
    }

    pub fn interface(&self) -> Interface {
        use Phase::*;
        let label = match &self.phase {
            AwaitingCheck => "Проверить обновления".into(),
            Checking => "Проверяем обновления…".into(),
            Current => "Установлена последняя версия".into(),
            CheckFailed => "Не удалось проверить. Повторить".into(),
            Available(package) => format!("Установить версию {}", package.version),
            Downloading(_) => "Скачиваем обновление…".into(),
            DownloadFailed(_) => "Повторить обновление".into(),
        };
        Interface {
            label,
            version: VERSION,
            ready: matches!(self.phase, Available(_) | DownloadFailed(_)),
            busy: matches!(self.phase, Checking | Downloading(_)),
        }
    }

    pub fn check(&mut self) {
        if matches!(self.phase, Phase::Checking | Phase::Downloading(_)) {
            return;
        }
        self.phase = Phase::Checking;
        let directory = self.directory.clone();
        self.start(move || {
            cleanup(&directory);
            Event::Checked(latest())
        });
    }

    pub fn activate(&mut self) {
        if let Phase::Available(package) | Phase::DownloadFailed(package) = &self.phase {
            let package = package.clone();
            self.phase = Phase::Downloading(package.clone());
            let directory = self.directory.clone();
            self.start(move || Event::Downloaded(download(&package, &directory)));
        } else {
            self.check();
        }
    }

    fn start(&self, work: impl FnOnce() -> Event + Send + 'static) {
        let sender = self.input.clone();
        let window = self.window;
        thread::spawn(move || {
            if sender.send(work()).is_ok() {
                unsafe { PostMessageW(window as HWND, super::UPDATE_EVENT, 0, 0) };
            }
        });
    }

    pub fn next(&mut self, autostart: bool) -> Option<Outcome> {
        let outcome = match self.output.try_recv().ok()? {
            Event::Checked(result) => match result {
                Ok(Some(package)) => {
                    let version = package.version.clone();
                    self.phase = Phase::Available(package);
                    if self.announced.as_ref() != Some(&version) {
                        self.announced = Some(version.clone());
                        return Some(Outcome::Available(version.to_string()));
                    }
                    Outcome::Changed
                }
                Ok(None) => {
                    self.phase = Phase::Current;
                    Outcome::Changed
                }
                Err(()) => {
                    self.phase = Phase::CheckFailed;
                    Outcome::Changed
                }
            },
            Event::Downloaded(result) => {
                let Phase::Downloading(package) = &self.phase else {
                    return Some(Outcome::Changed);
                };
                if result
                    .and_then(|installer| launch(installer, autostart))
                    .is_ok()
                {
                    Outcome::Installing
                } else {
                    self.phase = Phase::DownloadFailed(package.clone());
                    Outcome::Changed
                }
            }
        };
        Some(outcome)
    }
}

fn agent(seconds: u64) -> Agent {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn latest() -> Result<Option<Package>, ()> {
    let response = agent(15)
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", concat!("Buffer/", env!("CARGO_PKG_VERSION")))
        .call();
    let mut response = match response {
        Ok(response) if response.status() == StatusCode::OK => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        _ => return Err(()),
    };
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_METADATA)
        .read_to_vec()
        .map_err(|_| ())?;
    let release = serde_json::from_slice::<Release>(&body).map_err(|_| ())?;
    package_for(release, &Version::parse(VERSION).map_err(|_| ())?)
}

fn package_for(release: Release, current: &Version) -> Result<Option<Package>, ()> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = Version::parse(release.tag_name.strip_prefix('v').ok_or(())?).map_err(|_| ())?;
    if !version.pre.is_empty() || !version.build.is_empty() || &version <= current {
        return Ok(None);
    }
    if version.to_string().len() > 32 {
        return Err(());
    }
    let name = format!("Clip-Setup-{version}.exe");
    let asset = release
        .assets
        .into_iter()
        .find(|asset| {
            asset.name == name
                && asset.state == "uploaded"
                && (1..=MAX_INSTALLER).contains(&asset.size)
        })
        .ok_or(())?;
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .ok_or(())?;
    let mut bytes = [0; 32];
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(());
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16).map_err(|_| ())?;
    }
    Ok(Some(Package {
        version,
        name,
        size: asset.size,
        digest: bytes,
    }))
}

fn github_asset_url(location: &str) -> Option<Uri> {
    let uri: Uri = location.parse().ok()?;
    (uri.scheme_str() == Some("https")
        && matches!(
            uri.host(),
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
        )
        && uri.port().is_none()
        && !uri.authority()?.as_str().contains('@'))
    .then_some(uri)
}

fn download(package: &Package, directory: &Path) -> Result<NamedTempFile, ()> {
    let client = agent(120);
    let uri = format!(
        "https://github.com/{REPO}/releases/download/v{}/{}",
        package.version, package.name
    );
    let mut response = client.get(uri).call().map_err(|_| ())?;
    if response.status().is_redirection() {
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(())?;
        response = client
            .get(github_asset_url(location).ok_or(())?)
            .call()
            .map_err(|_| ())?;
    }
    if response.status() != StatusCode::OK {
        return Err(());
    }
    fs::create_dir_all(directory).map_err(|_| ())?;
    let mut file = tempfile::Builder::new()
        .prefix(UPDATE_PREFIX)
        .suffix(".exe")
        .tempfile_in(directory)
        .map_err(|_| ())?;
    let mut body = response.body_mut().as_reader().take(package.size + 1);
    verify_and_save(package, &mut body, &mut file)?;
    file.as_file().sync_all().map_err(|_| ())?;
    Ok(file)
}

fn verify_and_save(
    package: &Package,
    reader: &mut impl Read,
    file: &mut impl Write,
) -> Result<(), ()> {
    let mut hasher = Sha256::new();
    let mut total = 0;
    let mut buffer = [0; 32 * 1024];
    loop {
        let count = reader.read(&mut buffer).map_err(|_| ())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > package.size {
            return Err(());
        }
        let chunk = &buffer[..count];
        hasher.update(chunk);
        file.write_all(chunk).map_err(|_| ())?;
    }
    let digest: [u8; 32] = hasher.finalize().into();
    if total == package.size && digest == package.digest {
        Ok(())
    } else {
        Err(())
    }
}

fn launch(file: NamedTempFile, autostart: bool) -> Result<(), ()> {
    let app = std::env::current_exe().map_err(|_| ())?;
    let path = app.parent().ok_or(())?;
    // A Cargo build can check for updates, but only the installed executable can upgrade in place.
    if !app
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Buffer.exe"))
    {
        return Err(());
    }
    let install_dir = format!("/DIR={}", path.display());
    let parent = format!("/BUFFERPID={}", std::process::id());
    let startup = if autostart {
        "/MERGETASKS=startup"
    } else {
        "/MERGETASKS=!startup"
    };
    let installer = file.into_temp_path().keep().map_err(|_| ())?;
    if Command::new(&installer)
        .args([
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/NORESTARTAPPLICATIONS",
            "/BUFFERUPDATE=1",
            startup,
            &parent,
            &install_dir,
        ])
        .spawn()
        .is_err()
    {
        let _ = fs::remove_file(installer);
        return Err(());
    }
    Ok(())
}

fn cleanup(directory: &Path) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(UPDATE_PREFIX) && name.ends_with(".exe"))
            && entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| {
                    modified
                        .elapsed()
                        .is_ok_and(|age| age > Duration::from_secs(86_400))
                })
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, digest: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: format!("Clip-Setup-{}.exe", &tag[1..]),
                state: "uploaded".into(),
                size: 3,
                digest: Some(digest.into()),
            }],
        }
    }

    #[test]
    fn only_a_new_stable_version_with_an_installable_asset_is_offered() {
        let current = Version::new(1, 2, 0);
        let checksum = format!("sha256:{:x}", Sha256::digest(b"abc"));
        assert!(
            package_for(release("v1.10.0", &checksum), &current)
                .unwrap()
                .is_some()
        );
        for version in ["v1.2.0", "v1.0.0", "v2.0.0-beta.1", "v2.0.0+build"] {
            assert!(
                package_for(release(version, &checksum), &current)
                    .unwrap()
                    .is_none()
            );
        }
        assert!(package_for(release("v1.3.0", "sha256:missing"), &current).is_err());
    }

    #[test]
    fn corrupt_truncated_and_oversized_downloads_are_rejected() {
        let checksum = format!("sha256:{:x}", Sha256::digest(b"abc"));
        let package = package_for(release("v1.3.0", &checksum), &Version::new(1, 0, 0))
            .unwrap()
            .unwrap();
        assert!(verify_and_save(&package, &mut &b"abc"[..], &mut Vec::new()).is_ok());
        for data in [&b"def"[..], &b"ab"[..], &b"abcd"[..]] {
            assert!(verify_and_save(&package, &mut &data[..], &mut Vec::new()).is_err());
        }
        assert!(github_asset_url("https://release-assets.githubusercontent.com/path").is_some());
        assert!(
            github_asset_url("https://release-assets.githubusercontent.com.evil.example/path")
                .is_none()
        );
        assert!(github_asset_url("http://release-assets.githubusercontent.com/path").is_none());
    }
}
