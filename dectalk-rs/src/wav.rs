//! RIFF/WAVE files laid out as the DLL's wave-file output writes them: a 16-byte `fmt `
//! chunk straight into `data`, mono, also for µ-law.

/// 16-bit PCM, mono.
pub fn pcm16(pcm: &[i16], rate: u32) -> Vec<u8> {
    let mut out = header(1, 2, rate, pcm.len() as u32 * 2);
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// 8-bit µ-law (format tag 7), mono, through the engine's own encoder.
pub fn mulaw(pcm: &[i16], rate: u32) -> Vec<u8> {
    let mut out = header(7, 1, rate, pcm.len() as u32);
    out.extend(crate::ulaw::encode_all(pcm));
    out
}

fn header(tag: u16, bytes: u16, rate: u32, data_len: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * bytes as u32).to_le_bytes());
    out.extend_from_slice(&bytes.to_le_bytes());
    out.extend_from_slice(&(bytes * 8).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out
}
