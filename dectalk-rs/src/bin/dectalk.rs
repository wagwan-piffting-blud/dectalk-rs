//! Standalone DECtalk: text -> speech, played or written to a mono WAV.
//!
//! usage: dectalk [--voice NAME] [--rate R] [--pitch P] [--volume V] [-f text.txt | -] [text ...] [out.wav]
//!        more: [-o out.wav] [--8k | --8k-pcm] [-d main.dic] [-u user.dic | --no-user]
//!
//! With no output file (-o, or a last word ending in .wav) the speech plays. --voice is one of
//! the nine built-in voices (Paul, Betty, Harry, Frank, Dennis, Kit, Ursula, Rita, Wendy); rate
//! and pitch go from -10 to 10 (0 is the voice's own) and volume from 0 to 100, the scales every
//! ttsbuild engine's CLI shares. Inline commands in the text ([:np], [:rate 300] ...) still work
//! and come after these.
//!
//! Output: 11025 Hz 16-bit PCM (default), 8000 Hz mu-law (--8k, the DLL's telephone format) or
//! 8000 Hz 16-bit PCM (--8k-pcm).
//!
//! Both dictionaries are compiled in from dict/. A file on disk overrides them: the main dictionary
//! is found via -d, then $DECTALK_DIC, then dtalk_nws_us.dic next to the executable, in
//! <exe>/../share/dectalk, in the current directory, or (on Unix) in /usr/local/share/dectalk or
//! /usr/share/dectalk. The user dictionary (USER_NWS_US.DIC) is searched first beside the main
//! dictionary and then in the same places.
//!
//! `dectalk --ttsvoice voices|speak|serve` is ttsbuild's system speech protocol
//! (dectalk_rs::ttsvoice), which always uses the built-in dictionaries.
//!
//! `dectalk --version` prints the release; `--check-update` looks for a newer one and `--update`
//! installs it in place of this binary (ttsbuild/calver).

#[path = "../../../ttsbuild/ttsvoice/cli.rs"]
mod cli;
#[path = "../../../ttsbuild/calver/calver.rs"]
mod calver;
#[path = "../../../ttsbuild/calver/update.rs"]
mod update;

use std::borrow::Cow;
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dectalk_rs::tts::Tts;
use dectalk_rs::voices::{MAIN_DIC as BUILTIN_MAIN, USER_DIC as BUILTIN_USER, VOICES};

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Pcm11k,
    Ulaw8k,
    Pcm8k,
}

fn find(name: &str, first: Option<&Path>) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = first.into_iter().map(Path::to_path_buf).collect();
    if let Ok(exe) = env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
            dirs.push(d.join("../share/dectalk"));
        }
    }
    dirs.push(PathBuf::from("."));
    if cfg!(unix) {
        dirs.push(PathBuf::from("/usr/local/share/dectalk"));
        dirs.push(PathBuf::from("/usr/share/dectalk"));
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

fn wav_bytes(pcm: &[i16], fmt: Format) -> Vec<u8> {
    match fmt {
        Format::Pcm11k => dectalk_rs::wav::pcm16(pcm, 11025),
        Format::Pcm8k => dectalk_rs::wav::pcm16(pcm, 8000),
        Format::Ulaw8k => dectalk_rs::wav::mulaw(pcm, 8000),
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: dectalk [--voice NAME] [--rate R] [--pitch P] [--volume V] [-f text.txt | -] [text ...] [out.wav]");
    eprintln!("       more: [-o out.wav] [--8k | --8k-pcm] [-d main.dic] [-u user.dic | --no-user]");
    eprintln!("  Without an output file the speech plays.");
    eprintln!("  --voice   {}", VOICES.iter().map(|v| v.name).collect::<Vec<_>>().join(", "));
    eprintln!("  --rate    -10 to 10, 0 the voice's own (10 three times as fast)");
    eprintln!("  --pitch   -10 to 10, 0 the voice's own");
    eprintln!("  --volume  0 to 100");
    ExitCode::from(2)
}

fn number(flag: &str, v: Option<String>, lo: f64, hi: f64) -> Result<f64, String> {
    let v = v.ok_or_else(|| format!("{flag} needs a value"))?;
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n.clamp(lo, hi)),
        _ => Err(format!("{flag}: {v} is not a number")),
    }
}

fn main() -> ExitCode {
    if let Some(code) = update::handle("dectalk") {
        return ExitCode::from(code as u8);
    }
    dectalk_rs::ttsvoice::set_version(calver::VERSION);
    if let Some(code) = dectalk_rs::ttsvoice::dispatch() {
        return ExitCode::from(code as u8);
    }
    let mut out: Option<PathBuf> = None;
    let mut main_dic: Option<PathBuf> = env::var_os("DECTALK_DIC").map(PathBuf::from);
    let mut user_dic: Option<PathBuf> = None;
    let mut no_user = false;
    let mut fmt = Format::Pcm11k;
    let (mut voice, mut rate, mut pitch, mut volume) = (0usize, 0.0, 0.0, 100.0);
    let mut text: Vec<u8> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        let got = match a.as_str() {
            "-o" | "--out" => {
                out = args.next().map(PathBuf::from);
                Ok(())
            }
            "-d" => {
                main_dic = args.next().map(PathBuf::from);
                Ok(())
            }
            "-u" => {
                user_dic = args.next().map(PathBuf::from);
                Ok(())
            }
            "--no-user" => {
                no_user = true;
                Ok(())
            }
            "--8k" => {
                fmt = Format::Ulaw8k;
                Ok(())
            }
            "--8k-pcm" => {
                fmt = Format::Pcm8k;
                Ok(())
            }
            "--voice" => match args.next() {
                Some(n) => match dectalk_rs::ttsvoice::voice_named(&n) {
                    Some(i) => {
                        voice = i;
                        Ok(())
                    }
                    None => Err(format!("no voice {n}; the voices are {}",
                        VOICES.iter().map(|v| v.name).collect::<Vec<_>>().join(", "))),
                },
                None => Err("--voice needs a name".into()),
            },
            "--rate" => number(&a, args.next(), -10.0, 10.0).map(|n| rate = n),
            "--pitch" => number(&a, args.next(), -10.0, 10.0).map(|n| pitch = n),
            "--volume" => number(&a, args.next(), 0.0, 100.0).map(|n| volume = n),
            "-f" | "--file" => {
                let Some(p) = args.next() else {
                    return usage();
                };
                let read = if p == "-" { io::stdin().read_to_end(&mut text).map(|_| ()) } else { fs::read(&p).map(|b| text.extend(b)) };
                read.map_err(|e| format!("cannot read {p}: {e}"))
            }
            "-" => io::stdin().read_to_end(&mut text).map(|_| ()).map_err(|e| format!("cannot read the text: {e}")),
            "-h" | "--help" => return usage(),
            _ => {
                words.push(a);
                Ok(())
            }
        };
        if let Err(e) = got {
            eprintln!("dectalk: {e}");
            return ExitCode::from(2);
        }
    }
    if out.is_none() {
        out = cli::trailing_out(&mut words, !text.is_empty()).map(PathBuf::from);
    }
    if !words.is_empty() {
        if !text.is_empty() {
            text.push(b' ');
        }
        // Command-line text arrives as UTF-8; DECtalk reads Latin-1 bytes.
        let joined = words.join(" ");
        text.extend(joined.chars().map(|c| if (c as u32) < 0x100 { c as u8 } else { b'?' }));
    }
    if text.is_empty() {
        return usage();
    }
    let main_path = main_dic.or_else(|| find("dtalk_nws_us.dic", None));
    let main: Cow<[u8]> = match &main_path {
        Some(p) => match fs::read(p) {
            Ok(b) => Cow::Owned(b),
            Err(e) => {
                eprintln!("cannot read {}: {e}", p.display());
                return ExitCode::FAILURE;
            }
        },
        None => Cow::Borrowed(BUILTIN_MAIN),
    };
    let user: Option<Cow<[u8]>> = if no_user {
        None
    } else {
        match user_dic.or_else(|| find("USER_NWS_US.DIC", main_path.as_deref().and_then(Path::parent))) {
            Some(p) => fs::read(p).ok().map(Cow::Owned),
            None => Some(Cow::Borrowed(BUILTIN_USER)),
        }
    };

    let sample_rate = if fmt == Format::Pcm11k { 11025 } else { 8000 };
    let mut input = dectalk_rs::ttsvoice::commands(voice, rate, pitch, sample_rate).into_bytes();
    input.extend_from_slice(&text);
    let mut tts = Tts::new(&main, user.as_deref(), sample_rate);
    tts.speak(&input);
    let mut pcm = tts.take_pcm();
    if volume < 100.0 {
        let g = volume / 100.0;
        for s in &mut pcm {
            *s = (*s as f64 * g).round() as i16;
        }
    }
    let wav = wav_bytes(&pcm, fmt);
    let secs = pcm.len() as f64 / sample_rate as f64;
    match out {
        Some(p) if p.as_os_str() == "-" => {
            if let Err(e) = io::stdout().lock().write_all(&wav) {
                eprintln!("cannot write the audio: {e}");
                return ExitCode::FAILURE;
            }
        }
        Some(p) => {
            if let Err(e) = fs::File::create(&p).and_then(|mut f| f.write_all(&wav)) {
                eprintln!("cannot write {}: {e}", p.display());
                return ExitCode::FAILURE;
            }
            eprintln!("{} samples ({secs:.2} s) -> {}", pcm.len(), p.display());
        }
        None => {
            if let Err(e) = cli::play_wav(&wav) {
                eprintln!("dectalk: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
