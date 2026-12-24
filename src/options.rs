//! The user's settings, kept as JSON in the registry.

use crate::win::wide;
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::*;

pub const KEY: &str = r"SOFTWARE\CodeGator\TravelerScreenSaver";
const VALUE: &str = "AppOptions";
/// Far more than any settings need, in bytes.
const LARGEST: usize = 1 << 20;

pub const SYMBOL_SIZES: std::ops::RangeInclusive<i32> = 24..=64;
pub const SCROLL_SPEEDS: std::ops::RangeInclusive<i32> = 30..=150;

pub const HOT_SECONDS: std::ops::RangeInclusive<i32> = 1..=10;

/// The corners that can start the screen saver, with their names.
pub const CORNERS: [(&str, Corner); 5] = [
    ("Off", Corner::Off),
    ("Top left", Corner::TopLeft),
    ("Top right", Corner::TopRight),
    ("Bottom left", Corner::BottomLeft),
    ("Bottom right", Corner::BottomRight),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corner {
    Off,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn corner_named(name: &str) -> Corner {
    CORNERS
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(Corner::Off, |&(_, corner)| corner)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Options {
    /// The height of a front symbol, in pixels on a 1440 pixel high screen.
    pub symbol_size: i32,
    pub glow_color: String,
    /// How fast the front layer glides, in the same pixels per second.
    pub scroll_speed: i32,
    /// One of the names in `CORNERS`.
    pub hot_corner: String,
    /// How long the mouse rests in the corner before the saver starts.
    pub hot_seconds: i32,
    /// One of the names in `CORNERS`: while the mouse rests here, the screen saver does not start.
    pub block_corner: String,
    /// Whether the hot corner leaves things alone while a program is full screen, a presentation
    /// is on, or Windows has notifications turned off.
    pub spare_busy: bool,
    /// Whether the screen saver is dimmer, and draws less often, while the computer runs on its
    /// battery.
    pub battery_saver: bool,
    /// Whether a message or alert arrives with a sound.
    pub sound: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            symbol_size: 44,
            glow_color: "Orange".to_string(),
            scroll_speed: 70,
            hot_corner: "Off".to_string(),
            hot_seconds: 3,
            block_corner: "Off".to_string(),
            spare_busy: true,
            battery_saver: true,
            sound: true,
        }
    }
}

impl Options {
    /// Reads JSON, falling back to the default for each setting that is missing or unusable, so
    /// that one bad value does not take the rest with it.
    pub fn from_json(json: &str) -> Self {
        let mut options = Self::default();
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str(json) else {
            return options;
        };
        fn take<T: serde::de::DeserializeOwned>(
            map: &serde_json::Map<String, serde_json::Value>,
            name: &str,
            slot: &mut T,
        ) {
            if let Some(value) = map.get(name).and_then(|v| T::deserialize(v).ok()) {
                *slot = value;
            }
        }
        take(&map, "SymbolSize", &mut options.symbol_size);
        take(&map, "GlowColor", &mut options.glow_color);
        take(&map, "ScrollSpeed", &mut options.scroll_speed);
        take(&map, "HotCorner", &mut options.hot_corner);
        take(&map, "HotSeconds", &mut options.hot_seconds);
        take(&map, "BlockCorner", &mut options.block_corner);
        take(&map, "SpareBusy", &mut options.spare_busy);
        take(&map, "BatterySaver", &mut options.battery_saver);
        take(&map, "Sound", &mut options.sound);
        options.symbol_size = options
            .symbol_size
            .clamp(*SYMBOL_SIZES.start(), *SYMBOL_SIZES.end());
        options.scroll_speed = options
            .scroll_speed
            .clamp(*SCROLL_SPEEDS.start(), *SCROLL_SPEEDS.end());
        options.hot_seconds = options
            .hot_seconds
            .clamp(*HOT_SECONDS.start(), *HOT_SECONDS.end());
        options
    }

    pub fn corner(&self) -> Corner {
        corner_named(&self.hot_corner)
    }

    pub fn blocking_corner(&self) -> Corner {
        corner_named(&self.block_corner)
    }

    pub fn load() -> Self {
        Self::stored(KEY).unwrap_or_default()
    }

    /// What is saved under a registry key of the user's, if anything.
    pub fn stored(key: &str) -> Option<Self> {
        let (key, value) = (wide(key), wide(VALUE));
        // Ask how large the value is first, so that none is cut off.
        let mut bytes = 0u32;
        // SAFETY: The strings are NUL terminated. No buffer is given, so only the size is written,
        // to `bytes`.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut bytes,
            )
        };
        if status != 0 || bytes as usize > LARGEST {
            return None;
        }
        let mut buffer = vec![0u16; bytes as usize / 2 + 1];
        bytes = (buffer.len() * 2) as u32;
        // SAFETY: The strings are NUL terminated, and `bytes` is the size of `buffer`, so the value
        // cannot overrun it.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buffer[..(bytes as usize / 2).min(buffer.len())]);
        Some(Self::from_json(text.trim_end_matches('\0')))
    }

    pub fn save(&self) -> std::io::Result<()> {
        let json = wide(&serde_json::to_string(self)?);
        let (key, value) = (wide(KEY), wide(VALUE));
        let mut handle: HKEY = null_mut();
        // SAFETY: The string is NUL terminated, and `handle` is a local for the call to fill.
        let mut status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut handle,
                null_mut(),
            )
        };
        if status == 0 {
            // SAFETY: `handle` was just opened, and the size is that of `json` in bytes.
            status = unsafe {
                RegSetValueExW(
                    handle,
                    value.as_ptr(),
                    0,
                    REG_SZ,
                    json.as_ptr().cast(),
                    size_of_val(json.as_slice()) as u32,
                )
            };
            // SAFETY: `handle` is open, and is not used again.
            unsafe { RegCloseKey(handle) };
        }
        match status {
            0 => Ok(()),
            code => Err(std::io::Error::from_raw_os_error(code as i32)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let json = concat!(
            r#"{"SymbolSize":48,"GlowColor":"Lime","ScrollSpeed":90,"#,
            r#""HotCorner":"Top right","HotSeconds":4,"BlockCorner":"Bottom left","#,
            r#""SpareBusy":false,"BatterySaver":false,"Sound":false}"#
        );
        let options = Options::from_json(json);
        assert_eq!((options.symbol_size, options.scroll_speed), (48, 90));
        assert_eq!(options.corner(), Corner::TopRight);
        assert!(!options.sound);
        assert!(Options::from_json("{}").sound);
        assert_eq!(serde_json::to_string(&options).unwrap(), json);
    }

    #[test]
    fn one_bad_value_leaves_the_others() {
        let options = Options::from_json(
            r#"{"SymbolSize":"big","HotCorner":"Top left","HotSeconds":5,"Sound":3}"#,
        );
        assert_eq!(options.symbol_size, Options::default().symbol_size);
        assert_eq!(options.corner(), Corner::TopLeft);
        assert_eq!(options.hot_seconds, 5);
        assert!(options.sound);
        // Cut short, as by a crash while writing.
        assert_eq!(
            Options::from_json(r#"{"HotCorner":"Top l"#),
            Options::default()
        );
    }

    #[test]
    fn survives_bad_and_old_values() {
        assert_eq!(Options::from_json(""), Options::default());
        assert_eq!(Options::from_json("not json"), Options::default());
        let old = r#"{"FontSize":60,"GlowColor":"Orange","Speed":1000}"#;
        assert_eq!(Options::from_json(old), Options::default());
        let options = Options::from_json(r#"{"SymbolSize":0,"ScrollSpeed":9999}"#);
        assert_eq!((options.symbol_size, options.scroll_speed), (24, 150));
    }
}
