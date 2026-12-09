//! Save to File formats. 16-bit and µ-law WAV are the engine's own files
//! (`dectalk_rs::wav`), so at 8 kHz "mulaw-wav" is the DLL's telephone format
//! byte for byte; every µ-law byte comes from its encoder. The rest have no
//! counterpart in the DLL: A-law is the CCITT reference (Sun's g711.c), and an
//! A-law WAV carries the 18-byte `fmt ` and the `fact` chunk the format calls for.

use dectalk_rs::ulaw;
use dectalk_rs::wav;

/// `name` is one of the Save to File menu's values.
pub fn encode(name: &str, pcm: &[i16], rate: u32) -> Option<Vec<u8>> {
    Some(match name {
        "wav" => wav::pcm16(pcm, rate),
        "mulaw-wav" => wav::mulaw(pcm, rate),
        "wav8" => wave(1, rate, &pcm.iter().map(|&v| ((v >> 8) + 128) as u8).collect::<Vec<_>>()),
        "alaw-wav" => wave(6, rate, &pcm.iter().map(|&v| alaw(v)).collect::<Vec<_>>()),
        "au" => au(rate, &ulaw::encode_all(pcm)),
        "pcm" => pcm.iter().flat_map(|s| s.to_le_bytes()).collect(),
        "mulaw" => ulaw::encode_all(pcm),
        "alaw" => pcm.iter().map(|&v| alaw(v)).collect(),
        _ => return None,
    })
}

/// An 8-bit mono RIFF/WAVE: unsigned PCM (1) or A-law (6).
fn wave(tag: u16, rate: u32, data: &[u8]) -> Vec<u8> {
    let pcm = tag == 1;
    let fmt_len: u32 = if pcm { 16 } else { 18 };
    let fact_len: u32 = if pcm { 0 } else { 12 };
    let mut v = Vec::with_capacity(58 + data.len());
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(4 + 8 + fmt_len + fact_len + 8 + data.len() as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&fmt_len.to_le_bytes());
    v.extend_from_slice(&tag.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&8u16.to_le_bytes());
    if !pcm {
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(b"fact");
        v.extend_from_slice(&4u32.to_le_bytes());
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    }
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(data);
    v
}

/// Sun .au, µ-law (encoding 1), big-endian header.
fn au(rate: u32, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(24 + data.len());
    v.extend_from_slice(b".snd");
    for w in [24u32, data.len() as u32, 1, rate, 1] {
        v.extend_from_slice(&w.to_be_bytes());
    }
    v.extend_from_slice(data);
    v
}

fn alaw(pcm: i16) -> u8 {
    const SEG_END: [i32; 8] = [0x1f, 0x3f, 0x7f, 0xff, 0x1ff, 0x3ff, 0x7ff, 0xfff];
    let mut v = (pcm as i32) >> 3;
    let mask = if v >= 0 {
        0xd5
    } else {
        v = -v - 1;
        0x55
    };
    let seg = SEG_END.iter().position(|&e| v <= e).unwrap_or(8) as i32;
    if seg >= 8 {
        return (0x7f ^ mask) as u8;
    }
    let mant = if seg < 2 { (v >> 1) & 0x0f } else { (v >> seg) & 0x0f };
    ((seg << 4 | mant) ^ mask) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values from the G.711 A-law table: silence, the extremes, and a mid code.
    #[test]
    fn alaw_matches_the_reference() {
        assert_eq!(alaw(0), 0xd5);
        assert_eq!(alaw(-8), 0x55);
        assert_eq!(alaw(32767), 0xaa);
        assert_eq!(alaw(-32768), 0x2a);
        assert_eq!(alaw(1000), 0xfa);
    }

    #[test]
    fn engine_formats_are_the_engine_files() {
        let pcm: Vec<i16> = (0..100).map(|k| (k * 300 - 15000) as i16).collect();
        assert_eq!(encode("wav", &pcm, 11025).unwrap(), wav::pcm16(&pcm, 11025));
        assert_eq!(encode("mulaw-wav", &pcm, 8000).unwrap(), wav::mulaw(&pcm, 8000));
        assert_eq!(encode("mulaw", &pcm, 8000).unwrap(), ulaw::encode_all(&pcm));
    }

    #[test]
    fn alaw_wav_has_fmt_and_fact() {
        let w = encode("alaw-wav", &[0i16; 10], 8000).unwrap();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        assert_eq!(u16::from_le_bytes([w[20], w[21]]), 6);
        assert_eq!(&w[38..42], b"fact");
        assert_eq!(&w[50..54], b"data");
        assert_eq!(w.len(), 58 + 10);
    }

    #[test]
    fn au_header() {
        let a = encode("au", &[0i16; 4], 11025).unwrap();
        assert_eq!(&a[0..4], b".snd");
        assert_eq!(u32::from_be_bytes(a[16..20].try_into().unwrap()), 11025);
        assert_eq!(a.len(), 28);
    }
}
