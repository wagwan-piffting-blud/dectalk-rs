//! `--ttsvoice voices|speak|serve`: the system speech protocol of ttsbuild
//! (ttsbuild/ttsvoice/PROTOCOL.md), answered the same by the CLI and the GUI.
//!
//! Every request renders in an engine of its own, as the CLI does, so a
//! repeated request gives the same samples and an engine panic ends only its
//! request. Inline commands in the text ([:np], [:rate 300], [:phoneme on] ...)
//! are carried out; the request's voice, rate and pitch come first, as
//! commands, so the text's own can override them.

use std::io::{self, BufRead, BufWriter, Read, Write};
use std::panic::{self, AssertUnwindSafe};

use crate::ph::engine::builtin_voice_params;
use crate::tts::Tts;
use crate::voices::{self, AP, VOICES, WPM};

const SAMPLE_RATE: u32 = 11025;
/// The most text one `serve` request may carry.
const MAX_TEXT: usize = 16 << 20;

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// The release the executable is (ttsbuild/calver), reported by `voices`;
/// set at start, as a library reading it at compile time would compile again
/// on every release.
pub fn set_version(v: &'static str) {
    let _ = VERSION.set(v);
}

fn version() -> &'static str {
    VERSION.get().copied().unwrap_or("dev")
}

/// `Some(exit code)` when this process was started as `<exe> --ttsvoice ...`.
pub fn dispatch() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--ttsvoice" {
        return None;
    }
    let rest: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
    Some(run(&rest))
}

/// `args` are those after `--ttsvoice`.
pub fn run(args: &[String]) -> i32 {
    let Some((cmd, rest)) = args.split_first() else {
        return usage("no command");
    };
    match cmd.as_str() {
        "voices" => voices_cmd(rest),
        "speak" => speak_cmd(rest),
        "serve" => serve_cmd(rest),
        other => usage(&format!("unknown command {other}")),
    }
}

fn usage(why: &str) -> i32 {
    eprintln!("--ttsvoice: {why}");
    eprintln!("usage: --ttsvoice voices [--voices DIR]...");
    eprintln!("       --ttsvoice speak --voice ID [--rate R] [--pitch P] [--volume V] [--wav] [--voices DIR]...");
    eprintln!("       --ttsvoice serve [--voices DIR]...");
    2
}

#[derive(Clone, Copy)]
struct Params {
    voice: usize,
    rate: f64,
    pitch: f64,
    volume: f64,
}

fn voice_index(id: &str) -> Option<usize> {
    VOICES.iter().position(|v| v.name.eq_ignore_ascii_case(id) && id.bytes().all(|b| b.is_ascii_lowercase()))
}

fn number(s: &str, lo: f64, hi: f64) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi))
}

/// The voice (an index in `VOICES`) and the protocol's rate and pitch as
/// commands to put in front of the text, and only where they differ from what
/// the engine would do anyway: empty for Paul at the defaults. The CLI's
/// --voice, --rate and --pitch use it too.
pub fn commands(voice: usize, rate: f64, pitch: f64, sample_rate: u32) -> String {
    let mut s = String::new();
    if voice != 0 {
        s.push_str(&format!("[:{}] ", VOICES[voice].code));
    }
    let wpm = ((WPM.2 as f64 * 3f64.powf(rate / 10.0)).round() as i32).clamp(WPM.0, WPM.1);
    if wpm != WPM.2 {
        s.push_str(&format!("[:rate {wpm}] "));
    }
    let base = builtin_voice_params(sample_rate, AP.0)[voice];
    let ap = ((base as f64 * 2f64.powf(pitch / 20.0)).round() as i32).clamp(AP.1, AP.2);
    if ap != base {
        s.push_str(&format!("[:dv ap {ap}] "));
    }
    s
}

/// The voice named `name` (Paul, betty, ...), as an index in `VOICES`.
pub fn voice_named(name: &str) -> Option<usize> {
    VOICES.iter().position(|v| v.name.eq_ignore_ascii_case(name))
}

/// The request as commands in front of the text: at the defaults with Paul,
/// the samples are the ones `dectalk` writes for the same text.
fn tagged(p: &Params, text: &str) -> Vec<u8> {
    let mut bytes = commands(p.voice, p.rate, p.pitch, SAMPLE_RATE).into_bytes();
    // A space, not the GUI's "?": a question mark would end the clause.
    bytes.extend(voices::latin1(text, b' '));
    bytes
}

enum Failed {
    Engine(String),
    Io(io::Error),
}

/// Where the text may be cut: after the whitespace that follows a clause's
/// punctuation, or any whitespace once a piece has grown long.
fn pieces(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..bytes.len() {
        let after_clause = matches!(bytes[i - 1], b'.' | b'!' | b'?' | b';' | b':' | b',' | b'\n');
        if bytes[i].is_ascii_whitespace() && (after_clause || i - start >= 400) {
            out.push(&bytes[start..=i]);
            start = i + 1;
        }
    }
    out.push(&bytes[start..]);
    out
}

/// Hands the samples to `sink` as the engine makes them, a clause or so at a
/// time. The engine's input is a pipe, as the DLL's was: fed in pieces, cut
/// anywhere, it makes the samples it makes for the whole text at once.
fn render(p: &Params, text: &str, sink: &mut dyn FnMut(&[i16]) -> io::Result<()>) -> Result<(), Failed> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(());
    }
    let bytes = tagged(p, text);
    let gain = p.volume / 100.0;
    let mut emit = |mut pcm: Vec<i16>| -> io::Result<()> {
        if pcm.is_empty() {
            return Ok(());
        }
        if gain < 1.0 {
            for s in &mut pcm {
                *s = (*s as f64 * gain).round() as i16;
            }
        }
        sink(&pcm)
    };
    let run = panic::catch_unwind(AssertUnwindSafe(|| -> io::Result<()> {
        let mut tts = Tts::new(voices::MAIN_DIC, Some(voices::USER_DIC), SAMPLE_RATE);
        let all = pieces(&bytes);
        let (last, init) = all.split_last().expect("one piece at least");
        for piece in init {
            tts.feed(piece);
            emit(tts.take_pcm())?;
        }
        tts.speak(last);
        emit(tts.take_pcm())
    }));
    match run {
        Ok(r) => r.map_err(Failed::Io),
        Err(e) => {
            let msg = e
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| e.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown".into());
            Err(Failed::Engine(format!("the engine stopped: {msg}")))
        }
    }
}

fn pcm_bytes(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn voices_cmd(args: &[String]) -> i32 {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--voices" if it.next().is_some() => {}
            _ => return usage(&format!("voices: unexpected {a}")),
        }
    }
    let list: Vec<String> = VOICES
        .iter()
        .map(|v| {
            format!(
                "{{\"id\":\"{}\",\"name\":\"{}\",\"lang\":\"en-US\",\"gender\":\"{}\",\"age\":\"{}\",\"sample_rate\":{SAMPLE_RATE},\"source\":\"built-in\"}}",
                v.name.to_ascii_lowercase(),
                v.name,
                v.gender,
                v.age
            )
        })
        .collect();
    let doc = format!(
        "{{\"protocol\":1,\"engine\":\"dectalk\",\"product\":\"DECTalk\",\"version\":\"{}\",\"vendor\":\"wagwan-piffting-blud\",\"voices\":[{}]}}\n",
        version(),
        list.join(",")
    );
    let mut out = io::stdout().lock();
    if out.write_all(doc.as_bytes()).and_then(|_| out.flush()).is_err() {
        return 1;
    }
    0
}

fn speak_cmd(args: &[String]) -> i32 {
    let mut id: Option<&str> = None;
    let mut p = Params { voice: 0, rate: 0.0, pitch: 0.0, volume: 100.0 };
    let mut wav = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let ok = match a.as_str() {
            "--voice" => it.next().map(|v| id = Some(v.as_str())).is_some(),
            "--rate" => it.next().and_then(|v| number(v, -10.0, 10.0)).map(|v| p.rate = v).is_some(),
            "--pitch" => it.next().and_then(|v| number(v, -10.0, 10.0)).map(|v| p.pitch = v).is_some(),
            "--volume" => it.next().and_then(|v| number(v, 0.0, 100.0)).map(|v| p.volume = v).is_some(),
            "--wav" => {
                wav = true;
                true
            }
            "--voices" => it.next().is_some(),
            _ => false,
        };
        if !ok {
            return usage(&format!("speak: bad or incomplete {a}"));
        }
    }
    let Some(id) = id else {
        return usage("speak needs --voice");
    };
    let mut raw = Vec::new();
    if let Err(e) = io::stdin().read_to_end(&mut raw) {
        eprintln!("cannot read the text: {e}");
        return 1;
    }
    let Some(voice) = voice_index(id) else {
        eprintln!("no voice {id}");
        return 1;
    };
    p.voice = voice;
    let mut pcm = Vec::new();
    let mut collect = |s: &[i16]| -> io::Result<()> {
        pcm.extend_from_slice(s);
        Ok(())
    };
    match render(&p, &String::from_utf8_lossy(&raw), &mut collect) {
        Ok(()) => {}
        Err(Failed::Engine(e)) => {
            eprintln!("{e}");
            return 1;
        }
        Err(Failed::Io(e)) => {
            eprintln!("{e}");
            return 1;
        }
    }
    let bytes = if wav { crate::wav::pcm16(&pcm, SAMPLE_RATE) } else { pcm_bytes(&pcm) };
    let mut out = io::stdout().lock();
    if out.write_all(&bytes).and_then(|_| out.flush()).is_err() {
        return 1;
    }
    0
}

fn frame(out: &mut impl Write, kind: u8, body: &[u8]) -> io::Result<()> {
    out.write_all(&[kind])?;
    out.write_all(&(body.len() as u32).to_le_bytes())?;
    out.write_all(body)
}

/// `speak <id> <rate> <pitch> <volume> <nbytes>`
fn parse_header(line: &[u8]) -> Option<(String, f64, f64, f64, usize)> {
    let line = std::str::from_utf8(line).ok()?;
    let w: Vec<&str> = line.split_ascii_whitespace().collect();
    if w.len() != 6 || w[0] != "speak" {
        return None;
    }
    let n: usize = w[5].parse().ok().filter(|&n| n <= MAX_TEXT)?;
    Some((
        w[1].to_string(),
        number(w[2], -10.0, 10.0)?,
        number(w[3], -10.0, 10.0)?,
        number(w[4], 0.0, 100.0)?,
        n,
    ))
}

fn serve_cmd(args: &[String]) -> i32 {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--voices" if it.next().is_some() => {}
            _ => return usage(&format!("serve: unexpected {a}")),
        }
    }
    let mut input = io::stdin().lock();
    let mut out = BufWriter::with_capacity(1 << 16, io::stdout().lock());
    let result = (|| -> io::Result<i32> {
        loop {
            let mut line = Vec::new();
            if input.read_until(b'\n', &mut line)? == 0 {
                return Ok(0);
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line == b"quit" {
                return Ok(0);
            }
            let Some((id, rate, pitch, volume, n)) = parse_header(&line) else {
                frame(&mut out, b'X', format!("bad request: {}", String::from_utf8_lossy(&line)).as_bytes())?;
                out.flush()?;
                return Ok(1);
            };
            let mut text = vec![0u8; n];
            input.read_exact(&mut text)?;
            let Some(voice) = voice_index(&id) else {
                frame(&mut out, b'X', format!("no voice {id}").as_bytes())?;
                out.flush()?;
                continue;
            };
            let p = Params { voice, rate, pitch, volume };
            frame(&mut out, b'F', &SAMPLE_RATE.to_le_bytes())?;
            let mut send = |pcm: &[i16]| -> io::Result<()> {
                for chunk in pcm.chunks(32768) {
                    frame(&mut out, b'A', &pcm_bytes(chunk))?;
                }
                // the front end plays a clause while the next one renders
                out.flush()
            };
            match render(&p, &String::from_utf8_lossy(&text), &mut send) {
                Ok(()) => frame(&mut out, b'E', &[])?,
                Err(Failed::Engine(e)) => frame(&mut out, b'X', e.as_bytes())?,
                Err(Failed::Io(e)) => return Err(e),
            }
            out.flush()?;
        }
    })();
    result.unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(voice: usize, rate: f64, pitch: f64) -> Params {
        Params { voice, rate, pitch, volume: 100.0 }
    }

    #[test]
    fn defaults_add_no_commands() {
        assert_eq!(tagged(&p(0, 0.0, 0.0), "Hello."), b"Hello.".to_vec());
        assert_eq!(tagged(&p(2, 0.0, 0.0), "Hello."), b"[:nh] Hello.".to_vec());
    }

    #[test]
    fn rate_and_pitch_scale_the_voice() {
        assert_eq!(tagged(&p(0, 10.0, 0.0), "a"), b"[:rate 540] a".to_vec());
        assert_eq!(tagged(&p(0, -10.0, 0.0), "a"), b"[:rate 75] a".to_vec());
        assert_eq!(tagged(&p(0, 0.0, 20.0 / 2.0), "a"), b"[:dv ap 170] a".to_vec());
    }

    #[test]
    fn ids_are_lowercase_names() {
        assert_eq!(voice_index("paul"), Some(0));
        assert_eq!(voice_index("wendy"), Some(8));
        assert_eq!(voice_index("Paul"), None);
        assert_eq!(voice_index("no-such-voice-0"), None);
    }

    #[test]
    fn pieces_cut_after_clauses() {
        assert_eq!(pieces(b"One. Two, three"), vec![&b"One. "[..], &b"Two, "[..], &b"three"[..]]);
        assert_eq!(pieces(b"x"), vec![&b"x"[..]]);
    }

    /// Fed a clause at a time, the engine makes what it makes for the whole text.
    #[test]
    fn pieces_render_as_the_whole() {
        let text = "[:nh] At 5:02 PM, a storm was near Noble; moving east! Is this a drill? No. [:rate 350] Fast. [:tone 440,500] Done.";
        let p = p(2, 3.0, -2.0);
        let mut streamed = Vec::new();
        let mut calls = 0;
        let mut sink = |s: &[i16]| -> io::Result<()> {
            streamed.extend_from_slice(s);
            calls += 1;
            Ok(())
        };
        assert!(render(&p, text, &mut sink).is_ok());
        assert!(calls > 3);
        let mut tts = Tts::new(voices::MAIN_DIC, Some(voices::USER_DIC), SAMPLE_RATE);
        tts.speak(&tagged(&p, text));
        assert_eq!(streamed, tts.take_pcm());
    }

    #[test]
    fn headers() {
        assert_eq!(parse_header(b"speak paul -3 0 100 5"), Some(("paul".into(), -3.0, 0.0, 100.0, 5)));
        assert_eq!(parse_header(b"speak paul 99 0 100 5").map(|h| h.1), Some(10.0));
        assert!(parse_header(b"speak paul x 0 100 5").is_none());
        assert!(parse_header(b"say paul 0 0 100 5").is_none());
    }
}
