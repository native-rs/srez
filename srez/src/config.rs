use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct Hotkey {
    pub mods: u8,
    pub key: u8,
}
impl Hotkey {
    pub const ALT: u8 = 1;
    pub const CTRL: u8 = 2;
    pub const SHIFT: u8 = 4;
    pub const WIN: u8 = 8;
    pub const CAPTURE: Self = Self {
        mods: Self::WIN | Self::SHIFT,
        key: b'S',
    };
    pub const FALLBACK: Self = Self {
        mods: Self::CTRL | Self::SHIFT,
        key: 0x77,
    };

    pub fn label(self) -> String {
        let mut parts = Vec::new();
        for (flag, label) in [
            (Self::WIN, "Win"),
            (Self::CTRL, "Ctrl"),
            (Self::ALT, "Alt"),
            (Self::SHIFT, "Shift"),
        ] {
            if self.mods & flag != 0 {
                parts.push(label.to_owned());
            }
        }
        let key = match self.key {
            b'A'..=b'Z' | b'0'..=b'9' => char::from(self.key).to_string(),
            0x70..=0x87 => format!("F{}", self.key - 0x6f),
            0x2c => "Print Screen".into(),
            value => format!("VK {value:02X}"),
        };
        parts.push(key);
        parts.join(" + ")
    }

    pub fn allowed(self) -> bool {
        matches!(self.key, b'A'..=b'Z' | b'0'..=b'9' | 0x70..=0x87 | 0x2c)
            && (self.mods != 0 || matches!(self.key, 0x70..=0x87 | 0x2c))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Mode {
    #[default]
    Shot,
    Edit,
    Video,
    Scroll,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shot => "В буфер",
            Self::Edit => "Снимок",
            Self::Video => "Запись",
            Self::Scroll => "Прокрутка",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}
impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Низкое",
            Self::Medium => "Среднее",
            Self::High => "Высокое",
        }
    }
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub capture: Hotkey,
    pub take_snipping_shortcut: bool,
    pub pin: Option<Hotkey>,
    pub default_mode: Mode,
    pub remember_mode: bool,
    #[serde(default)]
    pub editing_version: u32,
    pub stroke_width: u32,
    pub highlight_width: u32,
    pub blur_width: u32,
    pub blur_strength: u32,
    pub tools: crate::markup::ToolPrefs,
    #[serde(default)]
    pub(crate) palette_version: u32,
    pub mark_color: (u8, u8, u8),
    pub custom_color: (u8, u8, u8),
    pub last_mode: Mode,
    pub folder: PathBuf,
    pub fps: u32,
    pub cursor: bool,
    pub mic: bool,
    pub sound: bool,
    pub autorun: bool,
    pub mp4_quality: Quality,
    pub gif_quality: Quality,
}
impl Default for Config {
    fn default() -> Self {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        Self {
            capture: Hotkey::CAPTURE,
            take_snipping_shortcut: false,
            pin: Some(Hotkey {
                mods: Hotkey::CTRL | Hotkey::SHIFT,
                key: 0x78,
            }),
            default_mode: Mode::Edit,
            remember_mode: true,
            editing_version: 1,
            stroke_width: 4,
            highlight_width: 22,
            blur_width: 44,
            blur_strength: 15,
            tools: Default::default(),
            palette_version: 2,
            mark_color: crate::capture::COLORS[0],
            custom_color: (194, 68, 46),
            last_mode: Mode::Edit,
            folder: home.join("Videos").join("Срез"),
            fps: 30,
            cursor: true,
            mic: false,
            sound: false,
            autorun: false,
            mp4_quality: Quality::Medium,
            gif_quality: Quality::Medium,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Srez")
            .join("settings.json")
    }

    #[cfg(test)]
    pub fn capture_binding(&self) -> Hotkey {
        self.capture_binding_for(true)
    }

    pub fn capture_binding_for(&self, integration_enabled: bool) -> Hotkey {
        if self.capture == Hotkey::CAPTURE && !(self.take_snipping_shortcut && integration_enabled) {
            if self.pin == Some(Hotkey::FALLBACK) {
                Hotkey {
                    mods: Hotkey::FALLBACK.mods,
                    key: 0x79,
                }
            } else {
                Hotkey::FALLBACK
            }
        } else {
            self.capture
        }
    }

    fn read_settings(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
        use std::io::{Error, ErrorKind, Read};
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        const LIMIT: u64 = 1024 * 1024;
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(Error::new(ErrorKind::InvalidData, "Файл настроек слишком большой."));
        }
        Ok(Some(bytes))
    }

    pub fn load(path: &Path) -> Self {
        let mut config: Self = Self::read_settings(path)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        if !config.capture.allowed() {
            config.capture = Hotkey::CAPTURE;
        }
        config.pin = config
            .pin
            .filter(|key| key.allowed() && *key != config.capture);
        config.fps = if config.fps == 60 { 60 } else { 30 };
        config.stroke_width = config.stroke_width.clamp(1, 30);
        config.highlight_width = config.highlight_width.clamp(8, 80);
        config.blur_width = config.blur_width.clamp(8, 160);
        config.blur_strength = config.blur_strength.clamp(3, 40);
        if config.editing_version == 0 {
            // Preserve a saved fixed startup mode. Profiles without this key
            // already inherit the current default from serde.
            config.editing_version = 1;
        }
        config.migrate_palette();
        config
    }

    fn migrate_palette(&mut self) {
        use crate::capture::{COLORS, LEGACY_COLORS};

        if self.palette_version >= 2 {
            return;
        }
        if self.mark_color != self.custom_color {
            if self.palette_version == 0 {
                if let Some(index) = LEGACY_COLORS
                    .iter()
                    .position(|color| *color == self.mark_color)
                {
                    self.mark_color = COLORS[index];
                }
            } else if self.mark_color == (0, 101, 255) {
                self.mark_color = COLORS[3];
            }
        }
        self.palette_version = 2;
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};
        // A failed load uses defaults for this session. Keep the original file recoverable.
        let mut output = serde_json::to_value(self)?;
        if let Some(bytes) = Self::read_settings(path)? {
            let previous: Self = serde_json::from_slice(&bytes).map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Повреждён settings.json. Сохрани его копию и переименуй файл.",
                )
            })?;
            let document: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&bytes)?;
            if previous.editing_version > 1
                || previous.palette_version > 2
                || document.contains_key("schema_version")
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Настройки другой версии оставлены без изменений.",
                ));
            }
            if let Some(values) = output.as_object_mut() {
                for (key, value) in document {
                    values.entry(key).or_insert(value);
                }
            }
        }
        let bytes = serde_json::to_vec_pretty(&output)?;
        if bytes.len() > 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Файл настроек слишком большой.",
            ));
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = path.with_extension(format!(
            "{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| -> std::io::Result<()> {
            file.write_all(&bytes)?;
            file.flush()?;
            drop(file);
            for _ in 0..3 {
                match std::fs::rename(&temp, path) {
                    Err(err)
                        if cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32 | 33)) =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                    result => return result,
                }
            }
            std::fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    pub fn startup_mode(&self) -> Mode {
        if self.remember_mode {
            self.last_mode
        } else {
            self.default_mode
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saving_after_fallback_preserves_unreadable_or_future_settings() {
        let dir = std::env::temp_dir().join(format!("srez-invalid-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("settings.json");
        for original in [
            "{",
            r#"{"fps":"broken"}"#,
            r#"{"schema_version":3}"#,
            r#"{"editing_version":2}"#,
            r#"{"palette_version":3}"#,
        ] {
            std::fs::write(&file, original).unwrap();
            assert!(Config::load(&file).save(&file).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_keeps_unknown_fields_and_applies_known_changes() {
        let dir = std::env::temp_dir().join(format!("srez-fields-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{"fps":30,"extra":{"value":true}}"#).unwrap();
        let mut settings = Config::load(&file);
        settings.fps = 60;
        settings.save(&file).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(data["extra"]["value"], true);
        assert_eq!(data["fps"], 60);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_profiles_open_the_editor_and_keep_existing_quick_capture() {
        assert_eq!(Config::default().startup_mode(), Mode::Edit);
        let prior: Config = serde_json::from_str(r#"{"last_mode":"Shot","remember_mode":true}"#).unwrap();
        assert_eq!(prior.startup_mode(), Mode::Shot);
    }

    #[test]
    fn migration_keeps_explicit_quick_capture_without_a_last_mode() {
        let path = std::env::temp_dir().join(format!("srez-mode-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"default_mode":"Shot","remember_mode":false}"#).unwrap();
        let config = Config::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(config.startup_mode(), Mode::Shot);
        assert!(!config.remember_mode);
    }

    #[test]
    fn fresh_profiles_leave_win_shift_s_to_windows_and_saved_choice_does_not_change() {
        let fresh: Config = serde_json::from_str("{}").unwrap();
        assert!(!fresh.take_snipping_shortcut);
        assert_eq!(fresh.capture_binding(), Hotkey::FALLBACK);
        let explicit: Config = serde_json::from_str(r#"{"take_snipping_shortcut":true}"#).unwrap();
        assert!(explicit.take_snipping_shortcut);
        assert_eq!(explicit.capture_binding(), Hotkey::CAPTURE);
    }

    #[test]
    fn migrating_presets_keeps_explicit_custom_colors() {
        let mut preset: Config = serde_json::from_str(r#"{"mark_color":[251,99,106]}"#).unwrap();
        preset.migrate_palette();
        assert_eq!(preset.mark_color, crate::capture::COLORS[0]);
        let mut custom: Config =
            serde_json::from_str(r#"{"mark_color":[251,99,106],"custom_color":[251,99,106]}"#)
                .unwrap();
        custom.migrate_palette();
        assert_eq!(custom.mark_color, (251, 99, 106));
    }
    #[test]
    fn migrating_blue_preset_keeps_a_custom_blue() {
        let mut preset: Config =
            serde_json::from_str(r#"{"palette_version":1,"mark_color":[0,101,255]}"#).unwrap();
        preset.migrate_palette();
        assert_eq!(preset.mark_color, crate::capture::COLORS[3]);
        let mut custom: Config = serde_json::from_str(
            r#"{"palette_version":1,"mark_color":[0,101,255],"custom_color":[0,101,255]}"#,
        )
        .unwrap();
        custom.migrate_palette();
        assert_eq!(custom.mark_color, (0, 101, 255));
    }

    #[test]
    fn restoring_windows_preserves_a_custom_capture_binding_and_the_pin_binding() {
        let mut config = Config {
            take_snipping_shortcut: false,
            pin: Some(Hotkey::FALLBACK),
            ..Config::default()
        };
        assert_eq!(
            config.capture_binding(),
            Hotkey {
                mods: Hotkey::CTRL | Hotkey::SHIFT,
                key: 0x79
            }
        );
        config.capture = Hotkey {
            mods: Hotkey::ALT,
            key: b'Q',
        };
        assert_eq!(config.capture_binding(), config.capture);
        config.take_snipping_shortcut = true;
        assert_eq!(config.capture_binding(), config.capture);
    }
}
