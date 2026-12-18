//! Fork-specific defaults shared by startup, the settings menu and the GPU.
//! Keep the process environment intact. Each consumer still parses its own values.

use std::env::VarError;
use std::ffi::OsString;

pub fn is_smooth(value: &str) -> bool {
    let value = value.trim();
    value.eq_ignore_ascii_case("smooth-criminal") || value.eq_ignore_ascii_case("smooth")
}

/// The eight extra values previously supplied by the Americas launch profile.
/// The GPU's original twelve switches keep their own parsing and dependency rules.
pub const SMOOTH_DEFAULTS: &[(&str, &str)] = &[
    ("LARP_CACHE_PACK", "0"),
    ("LARP_DEFER_UPSCALER_RESET", "1"),
    ("LARP_FG_PAUSE_SPEED", "0"),
    ("LARP_FSR_FG_PROXY", "0"),
    ("LARP_HEAP_GROW_ONE", "1"),
    ("LARP_KEPT_MIPS_MB", "768"),
    ("LARP_RESOLUTION", "2560x1440"),
    ("LARP_UPLOAD_HEAP_RETAIN", "1"),
];

fn resolve(name: &str, read: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    read(name).or_else(|| {
        let &(_, value) = SMOOTH_DEFAULTS.iter().find(|&&(key, _)| key == name)?;
        read("LARP_PERF_PROFILE")?
            .to_str()
            .filter(|s| is_smooth(s))
            .map(|_| value.into())
    })
}

pub fn var_os(name: &str) -> Option<OsString> {
    resolve(name, |key| std::env::var_os(key))
}

pub fn var(name: &str) -> Result<String, VarError> {
    var_os(name)
        .ok_or(VarError::NotPresent)?
        .into_string()
        .map_err(VarError::NotUnicode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_profiles_inherit_missing_values() {
        for &(key, value) in SMOOTH_DEFAULTS {
            for profile in ["smooth-criminal", " Smooth ", "SMOOTH-CRIMINAL"] {
                let read = |k: &str| (k == "LARP_PERF_PROFILE").then(|| profile.into());
                assert_eq!(resolve(key, read), Some(value.into()), "{key}");
            }
            for profile in [None, Some(""), Some("other")] {
                let read = |k: &str| {
                    if k == "LARP_PERF_PROFILE" {
                        profile.map(Into::into)
                    } else {
                        None
                    }
                };
                assert_eq!(resolve(key, read), None, "{key}");
            }
        }
    }

    #[test]
    fn explicit_values_even_empty_ones_win_before_reading_the_profile() {
        for &(key, _) in SMOOTH_DEFAULTS {
            for value in ["0", "1", "", "off", "1920x1080"] {
                let actual = resolve(key, |k| {
                    assert_eq!(k, key);
                    Some(value.into())
                });
                assert_eq!(actual, Some(value.into()));
            }
        }
    }

    #[test]
    fn paths_and_unrelated_settings_stay_external() {
        for key in [
            "LARP_DATA_DIR",
            "LARP_CACHE_DIR",
            "LARP_FSR_PATH",
            "LARP_FRAME_RATE",
            "LARP_UPSCALER",
        ] {
            assert_eq!(
                resolve(key, |k| (k == "LARP_PERF_PROFILE").then(|| "smooth".into())),
                None
            );
        }
    }
}
