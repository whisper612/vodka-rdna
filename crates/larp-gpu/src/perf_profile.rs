//! Smooth Criminal is an opt-in set of defaults, resolved once without
//! mutating the process environment. Resource and device checks stay in
//! the individual consumers.

use std::env::VarError;
use std::sync::LazyLock;

pub(crate) static SETTINGS: LazyLock<Settings> =
    LazyLock::new(|| resolve(|key| std::env::var(key)));

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    pub upload_prewarm: bool,
    pub upload_adaptive: bool,
    pub upload_chunked: bool,
    pub upload_exact_max: bool,
    pub upload_large_retain: bool,
    pub first_send_retry: bool,
    pub slot_pace: bool,
    pub mip_early: bool,
    pub mip_burst: bool,
    pub mip_reuse: bool,
    pub mip_tail: bool,
    pub mip_buffer_memo: bool,
    pub adaptive_pacing: bool,
}

fn resolve(mut read: impl FnMut(&str) -> Result<String, VarError>) -> Settings {
    let smooth = read("LARP_PERF_PROFILE").is_ok_and(|s| larp_core::profile::is_smooth(&s));
    // Only missing variables inherit the profile. Keep the existing parsers:
    // Upload trims whitespace, the mip, slot and first-send switches require
    // exactly "1", and the pacing mode is a word.
    let mut enabled = |key: &str| match read(key) {
        Err(VarError::NotPresent) => smooth,
        Err(VarError::NotUnicode(_)) => false,
        Ok(s) if key == "LARP_FG_PACING" => s.trim().eq_ignore_ascii_case("adaptive"),
        Ok(s) if key.starts_with("LARP_UPLOAD_") => s.trim() == "1",
        Ok(s) => s == "1",
    };
    let upload_adaptive = enabled("LARP_UPLOAD_ADAPTIVE");
    // Legacy adaptive refill always implies prewarming, even with PREWARM=0.
    // In the opt-in profile, PREWARM=0 can disable just the startup worker.
    let upload_prewarm = enabled("LARP_UPLOAD_PREWARM") || (!smooth && upload_adaptive);
    Settings {
        upload_prewarm,
        upload_adaptive,
        upload_chunked: enabled("LARP_UPLOAD_CHUNKED"),
        upload_exact_max: enabled("LARP_UPLOAD_EXACT_MAX"),
        upload_large_retain: enabled("LARP_UPLOAD_LARGE_RETAIN"),
        first_send_retry: enabled("LARP_FIRST_SEND_RETRY"),
        slot_pace: enabled("LARP_SLOT_PACE"),
        mip_early: enabled("LARP_MIP_EARLY"),
        mip_burst: enabled("LARP_MIP_BURST"),
        mip_reuse: enabled("LARP_MIP_REUSE"),
        mip_tail: enabled("LARP_MIP_TAIL"),
        mip_buffer_memo: enabled("LARP_MIP_BUFFER_MEMO"),
        adaptive_pacing: enabled("LARP_FG_PACING"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = "LARP_PERF_PROFILE";
    const FLAGS: [(&str, &str); 13] = [
        ("LARP_UPLOAD_PREWARM", "1"),
        ("LARP_UPLOAD_ADAPTIVE", "1"),
        ("LARP_UPLOAD_CHUNKED", "1"),
        ("LARP_UPLOAD_EXACT_MAX", "1"),
        ("LARP_UPLOAD_LARGE_RETAIN", "1"),
        ("LARP_FIRST_SEND_RETRY", "1"),
        ("LARP_SLOT_PACE", "1"),
        ("LARP_MIP_EARLY", "1"),
        ("LARP_MIP_BURST", "1"),
        ("LARP_MIP_REUSE", "1"),
        ("LARP_MIP_TAIL", "1"),
        ("LARP_MIP_BUFFER_MEMO", "1"),
        ("LARP_FG_PACING", "adaptive"),
    ];

    fn settings(vars: &[(&str, &str)]) -> Settings {
        resolve(|key| {
            assert!(key == PROFILE || FLAGS.iter().any(|&(name, _)| name == key));
            vars.iter()
                .find(|&&(name, _)| name == key)
                .map(|&(_, value)| value.to_owned())
                .ok_or(VarError::NotPresent)
        })
    }

    fn switches(s: &Settings) -> [bool; 13] {
        [
            s.upload_prewarm,
            s.upload_adaptive,
            s.upload_chunked,
            s.upload_exact_max,
            s.upload_large_retain,
            s.first_send_retry,
            s.slot_pace,
            s.mip_early,
            s.mip_burst,
            s.mip_reuse,
            s.mip_tail,
            s.mip_buffer_memo,
            s.adaptive_pacing,
        ]
    }

    #[test]
    fn smooth_criminal_matches_explicit_settings() {
        let explicit = settings(&FLAGS);
        assert_eq!(switches(&explicit), [true; 13]);
        for profile in ["smooth-criminal", " Smooth-Criminal ", "smooth"] {
            assert_eq!(settings(&[(PROFILE, profile)]), explicit);
        }
    }

    #[test]
    fn individual_overrides_win_without_disabling_siblings() {
        for (i, &(key, _)) in FLAGS.iter().enumerate() {
            let mut expected = [true; 13];
            expected[i] = false;
            for off in ["0", "", "off", "invalid"] {
                let s = settings(&[(PROFILE, "smooth-criminal"), (key, off)]);
                assert_eq!(switches(&s), expected, "{key}={off}");
            }
        }
    }

    #[test]
    fn absent_or_unknown_profiles_preserve_legacy_rules() {
        assert_eq!(settings(&[]), Settings::default());
        for profile in ["", "0", "unknown"] {
            assert_eq!(settings(&[(PROFILE, profile)]), Settings::default());
            assert_eq!(
                settings(&[
                    (PROFILE, profile),
                    ("LARP_UPLOAD_ADAPTIVE", " 1 "),
                    ("LARP_UPLOAD_PREWARM", "0"),
                    ("LARP_MIP_TAIL", " 1 "),
                    ("LARP_FG_PACING", " ADAPTIVE ")
                ]),
                Settings {
                    upload_adaptive: true,
                    upload_prewarm: true,
                    adaptive_pacing: true,
                    ..Settings::default()
                }
            );
        }
    }
}
