//! DECTalk: text box, voice controls and an inline-command menu over the
//! `dectalk-rs` engine.
//!
//! Every render runs in a child: this same executable started with
//! `--render`, Latin-1 text on stdin, 16-bit samples on stdout. A fresh engine
//! per render is what the `dectalk` CLI does too, so the samples are the ones
//! it writes for the same text; and an engine panic, or a render too large to
//! hold, ends the child instead of the window and the text in it.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use dectalk_rs::ph::engine::builtin_voice_params;
use dectalk_rs::tts::Tts;
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{Manager, State};

mod formats;

static MAIN_DIC: &[u8] = include_bytes!("../../dectalk-rs/dict/dtalk_nws_us.dic");
static USER_DIC: &[u8] = include_bytes!("../../dectalk-rs/dict/USER_NWS_US.DIC");

/// The two rates the engine renders; the first is its default.
const RATES: [u32; 2] = [11025, 8000];

/// The built-in voices in voice-number order (FUN_1c0204b0's tables and the
/// [:name] keywords), with the command that selects each.
const VOICES: [(&str, &str); 9] = [
    ("Paul", "np"),
    ("Betty", "nb"),
    ("Harry", "nh"),
    ("Frank", "nf"),
    ("Dennis", "nd"),
    ("Kit", "nk"),
    ("Ursula", "nu"),
    ("Rita", "nr"),
    ("Wendy", "nw"),
];

/// [:rate]: the engine clamps to 75..600 and starts at 180.
const WPM: (i32, i32, i32) = (75, 600, 180);
/// [:dv ap] and [:dv pr]: their keyword positions and the DLL's clamps.
const AP: (u32, i32, i32) = (3, 50, 350);
const PR: (u32, i32, i32) = (4, 0, 250);

#[derive(Deserialize)]
struct Request {
    text: String,
    rate: u32,
    voice: usize,
    wpm: i32,
    pitch: i32,
    range: i32,
}

#[derive(Serialize, Clone, Default)]
struct Notes {
    seconds: f32,
    /// Characters outside Latin-1, which the engine is sent as "?".
    unencodable: Vec<String>,
}

#[derive(Serialize, Clone)]
struct Voice {
    name: &'static str,
    code: &'static str,
    /// Its own average pitch and pitch range, per entry of `rates`.
    pitch: Vec<i32>,
    range: Vec<i32>,
}

#[derive(Serialize, Clone)]
struct Info {
    rates: Vec<u32>,
    voices: Vec<Voice>,
    /// [min, max, default]
    wpm: [i32; 3],
    pitch: [i32; 2],
    range: [i32; 2],
}

struct App {
    info: Info,
    last: Mutex<Notes>,
}

fn build_info() -> Info {
    let per_rate = |idx: u32| RATES.map(|r| builtin_voice_params(r, idx));
    let (ap, pr) = (per_rate(AP.0), per_rate(PR.0));
    let voices = VOICES
        .iter()
        .enumerate()
        .map(|(n, &(name, code))| Voice {
            name,
            code,
            pitch: ap.iter().map(|v| v[n]).collect(),
            range: pr.iter().map(|v| v[n]).collect(),
        })
        .collect();
    Info {
        rates: RATES.to_vec(),
        voices,
        wpm: [WPM.0, WPM.1, WPM.2],
        pitch: [AP.1, AP.2],
        range: [PR.1, PR.2],
    }
}

impl App {
    /// The settings become commands in front of the text, and only where they
    /// differ from what the engine would use anyway: untouched, a render is
    /// exactly what `dectalk` renders for the same text. A voice change resets
    /// [:dv], so it goes first.
    fn tagged(&self, r: &Request) -> Result<String, String> {
        let ri = RATES.iter().position(|&x| x == r.rate).ok_or_else(|| format!("{} Hz is not offered", r.rate))?;
        let voice = self.info.voices.get(r.voice).ok_or("no such voice")?;
        let mut s = String::new();
        if r.voice != 0 {
            s.push_str(&format!("[:{}] ", voice.code));
        }
        if r.wpm != WPM.2 {
            s.push_str(&format!("[:rate {}] ", r.wpm.clamp(WPM.0, WPM.1)));
        }
        let mut dv = String::new();
        if r.pitch != voice.pitch[ri] {
            dv.push_str(&format!(" ap {}", r.pitch.clamp(AP.1, AP.2)));
        }
        if r.range != voice.range[ri] {
            dv.push_str(&format!(" pr {}", r.range.clamp(PR.1, PR.2)));
        }
        if !dv.is_empty() {
            s.push_str(&format!("[:dv{dv}] "));
        }
        s.push_str(r.text.trim());
        Ok(s)
    }

    fn remember(&self, r: &Request, samples: usize) -> Notes {
        let n = Notes { seconds: samples as f32 / r.rate as f32, unencodable: unencodable(&r.text) };
        *self.last.lock().unwrap() = n.clone();
        n
    }
}

/// Typographic punctuation has an ASCII form the engine reads as intended;
/// anything else past Latin-1 goes as "?", as the CLI sends it.
fn latin1(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}' | '\u{2032}' => out.push(b'\''),
            '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' | '\u{2033}' => out.push(b'"'),
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push(b'-'),
            '\u{2026}' => out.extend_from_slice(b"..."),
            c if (c as u32) < 0x100 => out.push(c as u8),
            _ => out.push(b'?'),
        }
    }
    out
}

fn unencodable(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in text.chars() {
        let mapped = latin1(c.encode_utf8(&mut [0; 4]));
        if mapped == b"?" && c != '?' && !out.iter().any(|s| s.starts_with(c)) {
            out.push(c.to_string());
        }
    }
    out
}

/// "thread 'main' (123) panicked at src/ph/mem.rs:81:9:\nunmapped access ..." -> the message.
fn panic_message(log: &str) -> Option<String> {
    let mut lines = log.lines();
    lines.find(|l| l.contains("panicked at"))?;
    lines.next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

/// Render in a child process; the samples, 16-bit little-endian mono at `r.rate`.
fn render(app: &App, r: &Request) -> Result<Vec<u8>, String> {
    let text = app.tagged(r)?;
    if r.text.trim().is_empty() {
        return Err("nothing to speak".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--render")
        .arg(r.rate.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the renderer: {e}"))?;
    // the child reads all of stdin before it writes anything, so this cannot deadlock
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(&latin1(&text))
        .map_err(|e| format!("cannot send the text: {e}"))?;
    let out = child.wait_with_output().map_err(|e| format!("the renderer failed: {e}"))?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr);
        return Err(match panic_message(&log) {
            Some(m) => format!("the engine stopped: {m}"),
            None => format!("the renderer stopped ({})", out.status),
        });
    }
    if out.stdout.is_empty() {
        return Err("the engine produced no audio".into());
    }
    Ok(out.stdout)
}

fn samples(pcm: &[u8]) -> Vec<i16> {
    pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

#[tauri::command]
fn info(app: State<'_, Arc<App>>) -> Info {
    app.info.clone()
}

/// The WAV for `req`, as raw bytes; `notes` has what could not be sent.
#[tauri::command]
async fn speak(app: State<'_, Arc<App>>, req: Request) -> Result<Response, String> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let pcm = samples(&render(&app, &req)?);
        app.remember(&req, pcm.len());
        Ok(Response::new(dectalk_rs::wav::pcm16(&pcm, req.rate)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Render `req` into `path` in `format` (see `formats::encode`).
#[tauri::command]
async fn save(app: State<'_, Arc<App>>, req: Request, path: String, format: String) -> Result<Notes, String> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let pcm = samples(&render(&app, &req)?);
        let data = formats::encode(&format, &pcm, req.rate).ok_or_else(|| format!("unknown format {format}"))?;
        std::fs::write(&path, data).map_err(|e| format!("cannot write {path}: {e}"))?;
        Ok(app.remember(&req, pcm.len()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn notes(app: State<'_, Arc<App>>) -> Notes {
    app.last.lock().unwrap().clone()
}

/// The child: text on stdin, samples on stdout, a panic's report on stderr.
fn render_child(rate: &str) -> i32 {
    let rate: u32 = match rate.parse() {
        Ok(r) if RATES.contains(&r) => r,
        _ => {
            eprintln!("bad rate {rate}");
            return 2;
        }
    };
    let mut text = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut text) {
        eprintln!("cannot read the text: {e}");
        return 2;
    }
    let mut tts = Tts::new(MAIN_DIC, Some(USER_DIC), rate);
    tts.speak(&text);
    let pcm = tts.take_pcm();
    let mut bytes = Vec::with_capacity(pcm.len() * 2);
    for s in &pcm {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    let mut out = std::io::stdout().lock();
    if out.write_all(&bytes).and_then(|_| out.flush()).is_err() {
        return 1;
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--render") {
        std::process::exit(render_child(args.get(2).map(String::as_str).unwrap_or("11025")));
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            app.manage(Arc::new(App { info: build_info(), last: Mutex::new(Notes::default()) }));

            #[allow(unused_mut)]
            let mut window = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .title("DECTalk")
                .inner_size(780.0, 700.0)
                .min_inner_size(600.0, 540.0);
            // Tauri's own WebView2 arguments replace
            // WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS, so a DevTools port for
            // tools/cdp.py has to come through here. The first three are
            // Tauri's defaults.
            #[cfg(windows)]
            if let Ok(port) = std::env::var("DECTALK_DEVTOOLS_PORT") {
                window = window.additional_browser_args(&format!(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                     --remote-debugging-port={port}"
                ));
            }
            window.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![info, speak, save, notes])
        .run(tauri::generate_context!())
        .expect("error while running DECTalk");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App { info: build_info(), last: Mutex::new(Notes::default()) }
    }

    fn req(voice: usize, rate: u32, wpm: i32, pitch: i32, range: i32) -> Request {
        Request { text: " Hello. ".into(), rate, voice, wpm, pitch, range }
    }

    /// The DLL's voice records: Paul 120 Hz / 100 % at 11 kHz, 122 Hz at 8 kHz; Harry 95 Hz.
    #[test]
    fn voice_defaults_come_from_the_tables() {
        let i = build_info();
        assert_eq!(i.voices[0].pitch, vec![120, 122]);
        assert_eq!(i.voices[0].range, vec![100, 100]);
        assert_eq!(i.voices[2].name, "Harry");
        assert_eq!(i.voices[2].pitch[0], 95);
    }

    #[test]
    fn defaults_add_no_commands() {
        let a = app();
        assert_eq!(a.tagged(&req(0, 11025, 180, 120, 100)).unwrap(), "Hello.");
        assert_eq!(a.tagged(&req(0, 8000, 180, 122, 100)).unwrap(), "Hello.");
        assert_eq!(a.tagged(&req(2, 11025, 180, 95, 100)).unwrap(), "[:nh] Hello.");
        assert_eq!(a.tagged(&req(0, 11025, 250, 150, 100)).unwrap(), "[:rate 250] [:dv ap 150] Hello.");
        assert_eq!(a.tagged(&req(0, 11025, 900, 120, 300)).unwrap(), "[:rate 600] [:dv pr 250] Hello.");
        assert!(a.tagged(&req(0, 22050, 180, 120, 100)).is_err());
    }

    #[test]
    fn typographic_punctuation_is_sent_as_ascii() {
        assert_eq!(latin1("It\u{2019}s \u{201c}café\u{201d} \u{2014} ok\u{2026} \u{263a}"), b"It's \"caf\xe9\" - ok... ?".to_vec());
        assert_eq!(unencodable("a \u{263a} b \u{2019} ? \u{263a}"), vec!["\u{263a}".to_string()]);
    }

    #[test]
    fn panic_message_is_the_line_after_the_location() {
        let log = "\nthread 'main' (1696356) panicked at src/ph/mem.rs:75:9:\nunmapped access 0x09d32e67 len 4\nnote: run with `RUST_BACKTRACE=1`";
        assert_eq!(panic_message(log).as_deref(), Some("unmapped access 0x09d32e67 len 4"));
    }
}
