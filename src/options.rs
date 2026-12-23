//! The user's settings, kept as JSON in the registry. The key, value name and
//! JSON layout match the C# version, so existing settings carry over.

use crate::win::wide;
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::*;

const KEY: &str = r"SOFTWARE\CodeGator\CG_Traveler";
const VALUE: &str = "AppOptions";

pub const FONT_FAMILY: &str = "MarsVoyager Travelers";
pub const FONT_SIZES: std::ops::RangeInclusive<i32> = 10..=200;
pub const SPEEDS: std::ops::RangeInclusive<i32> = 500..=5000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Options {
    pub font_size: i32,
    pub font_family: String,
    pub glow_color: String,
    /// Milliseconds between updates.
    pub speed: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            font_size: 60,
            font_family: FONT_FAMILY.to_string(),
            glow_color: "Orange".to_string(),
            speed: 1000,
        }
    }
}

impl Options {
    /// Reads JSON, falling back to the defaults for anything unusable.
    pub fn from_json(json: &str) -> Self {
        let mut options: Self = serde_json::from_str(json).unwrap_or_default();
        options.font_size = options
            .font_size
            .clamp(*FONT_SIZES.start(), *FONT_SIZES.end());
        options.speed = options.speed.clamp(*SPEEDS.start(), *SPEEDS.end());
        options
    }

    pub fn load() -> Self {
        let (key, value) = (wide(KEY), wide(VALUE));
        let mut buffer = [0u16; 2048];
        let mut bytes = size_of_val(&buffer) as u32;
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
            return Self::default();
        }
        let text = String::from_utf16_lossy(&buffer[..bytes as usize / 2]);
        Self::from_json(text.trim_end_matches('\0'))
    }

    pub fn save(&self) -> std::io::Result<()> {
        let json = wide(&serde_json::to_string(self)?);
        let (key, value) = (wide(KEY), wide(VALUE));
        let mut handle: HKEY = null_mut();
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
    fn reads_what_the_csharp_version_wrote() {
        let json = r#"{"FontSize":72,"FontFamily":"MarsVoyager Travelers","GlowColor":"Lime","Speed":1500}"#;
        let options = Options::from_json(json);
        assert_eq!(options.font_size, 72);
        assert_eq!(options.glow_color, "Lime");
        assert_eq!(options.speed, 1500);
        assert_eq!(serde_json::to_string(&options).unwrap(), json);
    }

    #[test]
    fn survives_bad_values() {
        assert_eq!(Options::from_json(""), Options::default());
        assert_eq!(Options::from_json("not json"), Options::default());
        let options = Options::from_json(r#"{"FontSize":0,"Speed":1}"#);
        assert_eq!((options.font_size, options.speed), (10, 500));
    }
}
