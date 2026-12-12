//! What the CLI, the GUI and `--ttsvoice` share: both dictionaries, the nine
//! built-in voices and the controls the engine clamps.

pub static MAIN_DIC: &[u8] = include_bytes!("../dict/dtalk_nws_us.dic");
pub static USER_DIC: &[u8] = include_bytes!("../dict/USER_NWS_US.DIC");

pub struct Voice {
    pub name: &'static str,
    /// The command that selects it, `[:np]` without the brackets and colon.
    pub code: &'static str,
    pub gender: &'static str,
    pub age: &'static str,
}

/// In voice-number order (FUN_1c0204b0's tables and the [:name] keywords).
/// Paul is the engine's default.
pub const VOICES: [Voice; 9] = [
    Voice { name: "Paul", code: "np", gender: "male", age: "adult" },
    Voice { name: "Betty", code: "nb", gender: "female", age: "adult" },
    Voice { name: "Harry", code: "nh", gender: "male", age: "adult" },
    Voice { name: "Frank", code: "nf", gender: "male", age: "senior" },
    Voice { name: "Dennis", code: "nd", gender: "male", age: "adult" },
    Voice { name: "Kit", code: "nk", gender: "female", age: "child" },
    Voice { name: "Ursula", code: "nu", gender: "female", age: "adult" },
    Voice { name: "Rita", code: "nr", gender: "female", age: "adult" },
    Voice { name: "Wendy", code: "nw", gender: "female", age: "adult" },
];

/// [:rate]: the engine clamps to 75..600 and starts at 180.
pub const WPM: (i32, i32, i32) = (75, 600, 180);
/// [:dv ap] and [:dv pr]: their keyword positions and the DLL's clamps.
pub const AP: (u32, i32, i32) = (3, 50, 350);
pub const PR: (u32, i32, i32) = (4, 0, 250);

/// Text as the engine reads it, Latin-1 bytes. Typographic punctuation has an
/// ASCII form the engine reads as intended; anything else past Latin-1 is
/// sent as `other`.
pub fn latin1(text: &str, other: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{2032}' => out.push(b'\''),
            '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{2033}' => out.push(b'"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push(b'-'),
            '\u{2026}' => out.extend_from_slice(b"..."),
            c if (c as u32) < 0x100 => out.push(c as u8),
            _ => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ph::engine::builtin_voice_params;

    /// [:dv sx]: 1 male, 0 female.
    #[test]
    fn genders_follow_the_voice_tables() {
        let sx = builtin_voice_params(11025, 0);
        for (v, s) in VOICES.iter().zip(sx) {
            assert_eq!(v.gender == "male", s == 1, "{}: sx {s}", v.name);
        }
    }
}
