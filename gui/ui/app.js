// DECTalk front end: the text box, the voice controls, Speak/Pause/Continue +
// Stop, Save to File, the inline-command menus and the Phoneme Builder.
// Synthesis is the Rust side's `speak` / `save`; this only edits text and
// plays the WAV.

"use strict";

const { invoke } = window.__TAURI__.core;
const dialog = window.__TAURI__.dialog;

const $ = (id) => document.getElementById(id);
const text = $("text");
const voiceSel = $("voice");
const rateSel = $("rate");
const formatSel = $("format");
const speakBtn = $("speakBtn");
const stopBtn = $("stopBtn");
const saveBtn = $("saveBtn");
const spinner = $("spinner");
const status = $("status");

// The loaded audio and the request it was made from. Speak replays or resumes
// it while they still match, and re-synthesizes once they don't.
let audio = null;
let audioKey = null;
let playback = "idle"; // idle | playing | paused
let busy = false;
let ready = false;

// The engine's voices, rates and limits, from `info`.
let info = null;

// [value, label, extension] for Save to File; the values are formats::encode's.
const FORMATS = [
    ["wav", "WAV, 16-bit", "wav"],
    ["mulaw-wav", "WAV, µ-law", "wav"],
    ["wav8", "WAV, 8-bit", "wav"],
    ["alaw-wav", "WAV, A-law", "wav"],
    ["au", "AU, µ-law", "au"],
    ["pcm", "Raw 16-bit PCM", "pcm"],
    ["mulaw", "Raw µ-law", "ulaw"],
    ["alaw", "Raw A-law", "alaw"],
];

function stored(key, def) {
    try {
        const v = localStorage.getItem("dectalk." + key);
        return v === null ? def : JSON.parse(v);
    } catch {
        return def;
    }
}

function store(key, v) {
    try {
        localStorage.setItem("dectalk." + key, JSON.stringify(v));
    } catch {
        // private window or blocked storage: settings just aren't remembered
    }
}

// ------------------------------------------------------------------ settings

// Rate is the engine's words per minute. Pitch ([:dv ap]) and pitch range
// ([:dv pr]) follow the voice's own values, which differ by voice and by
// sample rate, until a slider moves; null is "the voice's own".
let wpm = 180;
const explicit = { pitch: null, range: null };

const voiceNo = () => Number(voiceSel.value);
const rateIdx = () => Math.max(0, info.rates.indexOf(Number(rateSel.value)));
const voice = () => info.voices[voiceNo()];
const own = (key) => voice()[key][rateIdx()];
const value = (key) => explicit[key] ?? own(key);
const limits = (key) => (key === "wpm" ? info.wpm : info[key]);
const clamp = (v, key) => Math.min(limits(key)[1], Math.max(limits(key)[0], Math.round(v)));

function showSettings() {
    $("wpm").value = $("wpmN").value = wpm;
    for (const key of ["pitch", "range"]) {
        const v = value(key);
        $(key).value = $(key + "N").value = v;
        const auto = explicit[key] === null;
        $(key + "N").classList.toggle("auto", auto);
        const note = $(key + "Note");
        note.textContent = auto ? `${voice().name}’s own` : `${voice().name}’s: ${own(key)}`;
        note.title = auto ? "Move the slider to set your own" : "Defaults goes back to the voice’s own";
    }
    refreshTransport();
}

function setWpm(v) {
    wpm = clamp(v, "wpm");
    store("wpm", wpm);
    showSettings();
}

function setExplicit(key, v) {
    explicit[key] = v === null ? null : clamp(v, key);
    store(key, explicit[key]);
    showSettings();
}

function bindSlider(key, set) {
    const range = $(key);
    const num = $(key + "N");
    range.addEventListener("input", () => set(Number(range.value)));
    // Unparseable input snaps back; out-of-range input clamps.
    num.addEventListener("change", () => {
        const v = Number(num.value);
        if (Number.isFinite(v) && num.value.trim() !== "") {
            set(v);
        } else {
            showSettings();
        }
    });
}

bindSlider("wpm", setWpm);
bindSlider("pitch", (v) => setExplicit("pitch", v));
bindSlider("range", (v) => setExplicit("range", v));

for (const [v, label] of FORMATS) {
    formatSel.append(new Option(label, v));
}
formatSel.value = stored("format", "wav");
formatSel.addEventListener("change", () => store("format", formatSel.value));

voiceSel.addEventListener("change", () => {
    store("voice", voiceNo());
    showSettings();
});

rateSel.addEventListener("change", () => {
    store("rate", Number(rateSel.value));
    showSettings();
});

$("defaultsBtn").addEventListener("click", () => {
    wpm = info.wpm[2];
    explicit.pitch = explicit.range = null;
    store("wpm", wpm);
    store("pitch", null);
    store("range", null);
    showSettings();
});

function request(t) {
    return {
        text: t,
        rate: Number(rateSel.value),
        voice: voiceNo(),
        wpm,
        pitch: value("pitch"),
        range: value("range"),
    };
}

// ----------------------------------------------------------------- transport

function requestKey(t) {
    return JSON.stringify(request(t));
}

function setPlayback(p) {
    playback = p;
    refreshTransport();
}

function refreshTransport() {
    const stale = !ready || audioKey !== requestKey(text.value.trim());
    speakBtn.textContent = playback === "playing" ? "Pause"
        : playback === "paused" && !stale ? "Continue" : "Speak";
    stopBtn.disabled = playback === "idle";
    speakBtn.disabled = saveBtn.disabled = busy || !ready;
}

function setBusy(b) {
    busy = b;
    spinner.hidden = !b;
    refreshTransport();
}

function showStatus(msg, isError = false) {
    status.textContent = msg;
    status.title = msg;
    status.classList.toggle("error", isError);
}

function describe(notes) {
    const parts = [`${notes.seconds.toFixed(2)} s of audio`];
    if (notes.unencodable.length) {
        parts.push("not in Latin-1, read as “?”: " + notes.unencodable.join(" "));
    }
    return parts.join(" · ");
}

function stopAudio() {
    if (audio) {
        audio.pause();
        URL.revokeObjectURL(audio.src);
    }
    audio = null;
    audioKey = null;
}

async function speakText(t, preview = false) {
    stopAudio();
    setPlayback("idle");
    const req = request(t);
    const key = JSON.stringify(req);
    setBusy(true);
    try {
        let wav = await invoke("speak", { req });
        // raw bytes come back as an ArrayBuffer over the ipc: protocol, but as
        // a plain array of numbers if Tauri had to fall back to postMessage
        if (Array.isArray(wav)) {
            wav = new Uint8Array(wav);
        }
        const url = URL.createObjectURL(new Blob([wav], { type: "audio/wav" }));
        const a = new Audio(url);
        a.addEventListener("ended", () => {
            if (audio === a) {
                setPlayback("idle");
            }
        });
        audio = a;
        // a builder preview is not the document's audio
        audioKey = preview ? null : key;
        showStatus(describe(await invoke("notes")));
        await a.play();
        setPlayback("playing");
    } catch (e) {
        showStatus(String(e), true);
    } finally {
        setBusy(false);
    }
}

async function speak() {
    if (busy || !ready) {
        return;
    }
    if (playback === "playing") {
        audio.pause();
        setPlayback("paused");
        return;
    }
    const t = text.value.trim();
    if (!t) {
        return;
    }
    if (audio && audioKey === requestKey(t)) {
        if (playback === "idle") {
            audio.currentTime = 0;
        }
        await audio.play();
        setPlayback("playing");
        return;
    }
    if (await confirmMarkup(t, "Speak")) {
        await speakText(t);
    }
}

function stop() {
    if (audio) {
        audio.pause();
        audio.currentTime = 0;
    }
    setPlayback("idle");
}

async function save() {
    const t = text.value.trim();
    if (busy || !ready || !t || !(await confirmMarkup(t, "Save"))) {
        return;
    }
    const fmt = FORMATS.find((f) => f[0] === formatSel.value) || FORMATS[0];
    const path = await dialog.save({
        defaultPath: `dectalk.${fmt[2]}`,
        filters: [{ name: fmt[1], extensions: [fmt[2]] }],
    });
    if (!path) {
        return;
    }
    setBusy(true);
    try {
        const notes = await invoke("save", { req: request(t), path, format: fmt[0] });
        showStatus(`Saved ${path.split(/[\\/]/).pop()} · ` + describe(notes));
    } catch (e) {
        showStatus(String(e), true);
    } finally {
        setBusy(false);
    }
}

speakBtn.addEventListener("click", speak);
stopBtn.addEventListener("click", stop);
saveBtn.addEventListener("click", save);
text.addEventListener("input", refreshTransport);

// Commands and phoneme brackets the engine would not carry out as written,
// before rendering: a command error is spoken aloud.
async function confirmMarkup(t, verb) {
    const issues = [];
    const cmds = Commands.documentProblems(t);
    if (cmds.length) {
        issues.push(cmds.slice(0, 6).join("\n") + (cmds.length > 6 ? "\n…" : ""));
    }
    const ph = Phonemes.documentProblems(t);
    if (ph.length) {
        issues.push(ph.slice(0, 6).join("\n") + (ph.length > 6 ? "\n…" : ""));
    }
    if (issues.length === 0) {
        return true;
    }
    return ask("Some commands won’t act as written", issues.join("\n\n"), `${verb} Anyway`);
}

function ask(title, body, okLabel) {
    const d = $("confirm");
    $("confirmTitle").textContent = title;
    $("confirmBody").textContent = body;
    $("confirmOk").textContent = okLabel;
    d.returnValue = "cancel";
    d.showModal();
    return new Promise((resolve) => {
        d.addEventListener("close", () => resolve(d.returnValue === "ok"), { once: true });
    });
}

// ------------------------------------------------------------------- editing

// execCommand keeps the insertion on the textarea's undo stack.
function replaceRange(start, end, str) {
    text.focus();
    text.setSelectionRange(start, end);
    if (!document.execCommand("insertText", false, str)) {
        text.setRangeText(str, start, end, "end");
    }
    refreshTransport();
}

// The space a command needs after it at `pos`, unless one is already there.
const spaceAt = (pos) => (pos >= text.value.length || /\s/.test(text.value[pos]) ? "" : " ");

// Insert at the caret, after any selection. Punctuation glues to the word
// before it; a command is set apart.
function insertAt(str, glue = false) {
    const e = text.selectionEnd;
    const before = text.value.slice(0, e);
    const pad = !glue && before.length > 0 && !/\s$/.test(before) ? " " : "";
    replaceRange(e, e, pad + str + spaceAt(e));
}

// The selection, or the word the caret is in.
function selectionOrWord() {
    let { selectionStart: s, selectionEnd: e } = text;
    if (s === e) {
        while (s > 0 && !/\s/.test(text.value[s - 1])) {
            s--;
        }
        while (e < text.value.length && !/\s/.test(text.value[e])) {
            e++;
        }
    }
    return [s, e];
}

// A command that lasts until the next one: at the caret it is inserted; a
// selection is wrapped, with `close` putting the window's setting back after it.
function wrap(open, close) {
    const { selectionStart: s, selectionEnd: e } = text;
    if (s === e) {
        replaceRange(s, s, open + " ");
        return;
    }
    const selected = text.value.slice(s, e);
    replaceRange(s, e, `${open} ${selected} ${close}${spaceAt(e)}`);
}

// A [:mode] feature switched on for the selection, or for the word at the caret.
function modeWrap(feature) {
    const [s, e] = selectionOrWord();
    const selected = text.value.slice(s, e);
    replaceRange(s, e, `[:mode ${feature} on] ${selected} [:mode ${feature} off]${spaceAt(e)}`);
}

// A command for the word it stands in front of: before the caret's word, or
// before each selected word.
function wordTag(tag) {
    let { selectionStart: s, selectionEnd: e } = text;
    if (s === e) {
        while (s > 0 && !/\s/.test(text.value[s - 1])) {
            s--;
        }
        replaceRange(s, s, tag + " ");
        return;
    }
    replaceRange(s, e, text.value.slice(s, e).replace(/\S+/g, (w) => `${tag} ${w}`));
}

const voiceTag = (n) => `[:${info.voices[n].code}]`;

// The window's voice and the [:dv] its sliders set: a voice change resets
// [:dv], so after another voice both have to come back.
function restoreVoice() {
    const parts = [];
    for (const [key, p] of [["pitch", "ap"], ["range", "pr"]]) {
        if (explicit[key] !== null && explicit[key] !== own(key)) {
            parts.push(`${p} ${explicit[key]}`);
        }
    }
    return voiceTag(voiceNo()) + (parts.length ? ` [:dv ${parts.join(" ")}]` : "");
}

// --------------------------------------------------------------------- menus

// A row is { label, run, off } or null for a separator.
const row = (label, run, off = false) => ({ label, run, off });

function rates(pairs) {
    return pairs.map(([v, label]) => row(`${label} — ${v} wpm   [:rate ${v}]`, () => wrap(`[:rate ${v}]`, `[:rate ${wpm}]`)));
}

function menuRows(title) {
    switch (title) {
    case "Voice":
        return info.voices.map((v, n) => row(`${v.name}   ${voiceTag(n)}`, () => wrap(voiceTag(n), restoreVoice())));
    case "Rate":
        return rates([[75, "Slowest"], [120, "Slow"], [150, "A little slower"], [220, "A little faster"],
                      [300, "Fast"], [450, "Faster"], [600, "Fastest"]]);
    case "Pause":
        return [
            row("Silence, ¼ s   [_<250>]", () => insertPhonemes("_<250>")),
            row("Silence, ½ s   [_<500>]", () => insertPhonemes("_<500>")),
            row("Silence, 1 s   [_<1000>]", () => insertPhonemes("_<1000>")),
            row("Silence, 2 s   [_<2000>]", () => insertPhonemes("_<2000>")),
            null,
            row("Comma pause   ,", () => insertAt(",", true)),
            row("Clause pause   ;", () => insertAt(";", true)),
            row("Sentence pause   .", () => insertAt(".", true)),
        ];
    case "Say As":
        return [
            row("Spell out   [:mode spell on]", () => modeWrap("spell")),
            row("Math   [:mode math on]", () => modeWrap("math")),
            row("European numbers (1.234,5)   [:mode europe on]", () => modeWrap("europe")),
            null,
            row("Alternate pronunciation (read → red)   [:pronounce alternate]", () => wordTag("[:pronounce alternate]")),
            row("As a name   [:pronounce name]", () => wordTag("[:pronounce name]")),
        ];
    case "Punctuation":
        return [
            row("Read every mark aloud   [:punct all]", () => wrap("[:punct all]", "[:punct some]")),
            row("Default   [:punct some]", () => wrap("[:punct some]", "[:punct some]")),
            row("Ignore marks   [:punct none]", () => wrap("[:punct none]", "[:punct some]")),
            row("Pass   [:punct pass]", () => wrap("[:punct pass]", "[:punct some]")),
        ];
    case "Tone":
        return [
            row("440 Hz, ½ s   [:tone 440,500]", () => insertAt("[:tone 440,500]")),
            row("1000 Hz, 1 s   [:tone 1000,1000]", () => insertAt("[:tone 1000,1000]")),
            row("1050 Hz alert tone, 1 s   [:tone 1050,1000]", () => insertAt("[:tone 1050,1000]")),
            null,
            row("Dial tones (DTMF)   [:dial …]", insertDial),
        ];
    case "Phoneme":
        return [
            row("Phoneme input on   [:phoneme on]", () => insertAt("[:phoneme on]")),
            row("Insert phoneme brackets   Ctrl/⌘ ⇧ T", () => insertPhonemes("", true)),
            row("Phoneme Builder…   Ctrl/⌘ ⇧ P", openBuilder),
        ];
    }
    return [];
}

function closeMenus(except = null) {
    for (const ul of document.querySelectorAll(".menu ul")) {
        if (ul !== except) {
            ul.hidden = true;
        }
    }
}

function fillMenu(ul, title) {
    ul.replaceChildren();
    for (const r of menuRows(title)) {
        const li = document.createElement("li");
        if (r === null) {
            li.className = "sep";
        } else {
            const b = document.createElement("button");
            b.type = "button";
            b.textContent = r.label;
            b.disabled = r.off;
            b.addEventListener("click", () => {
                closeMenus();
                r.run();
            });
            li.append(b);
        }
        ul.append(li);
    }
}

for (const holder of document.querySelectorAll(".menu")) {
    const title = holder.dataset.title;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.textContent = title;
    btn.setAttribute("aria-haspopup", "true");
    const ul = document.createElement("ul");
    ul.hidden = true;
    // keep the textarea's selection: the menu must not take focus on press
    holder.addEventListener("mousedown", (e) => e.preventDefault());
    btn.addEventListener("click", () => {
        if (!ready) {
            return;
        }
        closeMenus(ul);
        if (ul.hidden) {
            fillMenu(ul, title);
        }
        ul.hidden = !ul.hidden;
    });
    holder.append(btn, ul);
}
document.addEventListener("mousedown", (e) => {
    if (!e.target.closest(".menu")) {
        closeMenus();
    }
});
document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
        closeMenus();
    }
});

function insertDial() {
    const { selectionStart: s, selectionEnd: e } = text;
    const digits = "5551234";
    replaceRange(s, e, `[:dial ${digits}]` + spaceAt(e));
    const at = s + "[:dial ".length;
    text.setSelectionRange(at, at + digits.length);
}

// ------------------------------------------------------------------ phonemes

// A phoneme bracket in place of the selection, with [:phoneme on] in front
// unless phoneme input is on there already. `caretInside` leaves the caret
// between the brackets.
function insertPhonemes(body, caretInside = false, at = null) {
    const [s, e] = at || [text.selectionStart, text.selectionEnd];
    const before = text.value.slice(0, s);
    const pad = before.length > 0 && !/\s$/.test(before) ? " " : "";
    const on = Phonemes.onAt(text.value, s) ? "" : "[:phoneme on] ";
    const str = `${pad}${on}[${body}]`;
    replaceRange(s, e, str + spaceAt(e));
    if (caretInside) {
        const pos = s + str.length - 1;
        text.setSelectionRange(pos, pos);
    }
}

// With the caret inside a phoneme bracket the builder edits it; otherwise it
// inserts a new one in place of the selection, which is taken when the
// builder opens: by the time it closes the textarea has lost it.
let editing = null;
let target = [0, 0];

function elementAtCaret() {
    const { selectionStart: s, selectionEnd: e } = text;
    return Phonemes.elements(text.value).find((el) =>
        el.on && s >= el.bodyStart && e <= el.bodyStart + el.body.length) || null;
}

const builder = $("builder");
const phField = $("phField");

function buildGrids() {
    for (const p of Phonemes.inventory) {
        const b = document.createElement("button");
        b.type = "button";
        if (p.example) {
            b.title = `${p.code} as in “${p.example}”`
                + (p.kind === "e" ? " — the engine picks this one itself where it fits" : "");
            const i = p.example.toLowerCase().indexOf(p.sound);
            const ex = i < 0 ? p.example
                : `${p.example.slice(0, i)}<em>${p.example.slice(i, i + p.sound.length)}</em>`
                  + p.example.slice(i + p.sound.length);
            b.innerHTML = `<b>${p.code}</b><small>${ex}</small>`;
        } else {
            b.title = `${p.code} — read by the engine, but its rules chose it for no test word`;
            b.innerHTML = `<b>${p.code}</b><small>&nbsp;</small>`;
            b.classList.add("other");
        }
        b.addEventListener("click", () => {
            const stress = builder.querySelector("input[name=stress]:checked").value;
            const mark = p.kind === "v" || (p.kind === "e" && p.vowel) ? stress : "";
            appendItem(mark + p.code);
        });
        const group = { v: "v", c: "c", r: "rs", s: "rs", e: "eo", o: "eo" }[p.kind];
        builder.querySelector(`.grid[data-kind=${group}]`).append(b);
    }
}

function appendItem(item) {
    phField.value = Phonemes.join(phField.value, item);
    refreshBuilder();
}

function refreshBuilder() {
    const ph = phField.value;
    const issues = Phonemes.problems(ph);
    const respelled = Phonemes.respell(ph);
    $("readsAs").textContent = respelled ? "Reads as:  " + respelled : " ";
    const st = $("phStatus");
    if (!ph.trim()) {
        st.textContent = " ";
        st.classList.remove("bad");
    } else if (issues.length === 0) {
        const n = Phonemes.codes(ph).length;
        st.textContent = `${n} phoneme${n === 1 ? "" : "s"}`;
        st.classList.remove("bad");
    } else {
        st.textContent = issues.join("; ");
        st.classList.add("bad");
    }
    $("phPreview").disabled = issues.length > 0;
    $("phCommit").disabled = issues.length > 0;
}

function openBuilder() {
    if (builder.open || !ready) {
        return;
    }
    editing = elementAtCaret();
    target = [text.selectionStart, text.selectionEnd];
    phField.value = editing ? editing.body : "";
    $("phCommit").textContent = editing ? "Update" : "Insert";
    refreshBuilder();
    builder.showModal();
    phField.focus();
}

function commitBuilder() {
    const ph = phField.value.trim();
    if (Phonemes.problems(ph).length > 0) {
        return;
    }
    builder.close();
    if (editing) {
        replaceRange(editing.bodyStart, editing.bodyStart + editing.body.length, ph);
        return;
    }
    insertPhonemes(ph, false, target);
}

// The last phoneme, with its stress mark and length.
function removeLast() {
    const v = phField.value;
    const r = Phonemes.scan(v);
    if (r.error >= 0) {
        phField.value = v.slice(0, r.error).replace(/\s+$/, "");
        refreshBuilder();
        return;
    }
    const toks = r.tokens;
    let k = toks.length - 1;
    while (k >= 0 && toks[k].t !== "ph") {
        k--;
    }
    let cut = k < 0 ? 0 : toks[k].at;
    if (k > 0 && toks[k - 1].t === "stress") {
        cut = toks[k - 1].at;
    }
    phField.value = v.slice(0, cut).replace(/\s+$/, "");
    refreshBuilder();
}

buildGrids();
phField.addEventListener("input", refreshBuilder);
phField.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
        e.preventDefault();
        commitBuilder();
    }
});
$("breakItem").addEventListener("click", () => {
    if (phField.value.trim()) {
        phField.value = phField.value.replace(/\s+$/, "") + " ";
        refreshBuilder();
    }
    phField.focus();
});
$("silenceItem").addEventListener("click", () => {
    const ms = Math.min(9999, Math.max(1, Math.round(Number($("silenceMs").value) || 300)));
    appendItem(`_<${ms}>`);
});
$("phRemove").addEventListener("click", removeLast);
$("phClear").addEventListener("click", () => {
    phField.value = "";
    refreshBuilder();
});
$("phPreview").addEventListener("click", () => speakText(`[:phoneme on] [${phField.value.trim()}]`, true));
$("phCancel").addEventListener("click", () => builder.close());
$("phCommit").addEventListener("click", commitBuilder);
builder.addEventListener("close", () => text.focus());
$("phonemesBtn").addEventListener("click", openBuilder);

// ----------------------------------------------------------------- shortcuts

document.addEventListener("keydown", (e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (!mod || builder.open || $("confirm").open) {
        return;
    }
    const k = e.key.toLowerCase();
    if (e.key === "Enter") {
        e.preventDefault();
        speak();
    } else if (e.key === ".") {
        e.preventDefault();
        stop();
    } else if (k === "t" && e.shiftKey) {
        e.preventDefault();
        if (ready) {
            insertPhonemes("", true);
        }
    } else if (k === "p" && e.shiftKey) {
        e.preventDefault();
        openBuilder();
    } else if (k === "s" && !e.shiftKey) {
        e.preventDefault();
        save();
    }
});

// ----------------------------------------------------------------------- go

(async () => {
    try {
        info = await invoke("info");
    } catch (e) {
        showStatus(`cannot reach the engine: ${e}`, true);
        return;
    }
    info.voices.forEach((v, n) => voiceSel.append(new Option(v.name, n)));
    for (const r of info.rates) {
        rateSel.append(new Option(r === 8000 ? "8 kHz (telephone)" : `${(r / 1000).toFixed(3)} kHz`, r));
    }
    for (const key of ["wpm", "pitch", "range"]) {
        for (const el of [$(key), $(key + "N")]) {
            el.min = limits(key)[0];
            el.max = limits(key)[1];
        }
    }
    const v = stored("voice", 0);
    voiceSel.value = Number.isInteger(v) && v >= 0 && v < info.voices.length ? v : 0;
    const r = stored("rate", info.rates[0]);
    rateSel.value = info.rates.includes(r) ? r : info.rates[0];
    wpm = clamp(Number(stored("wpm", info.wpm[2])) || info.wpm[2], "wpm");
    for (const key of ["pitch", "range"]) {
        const x = stored(key, null);
        explicit[key] = typeof x === "number" ? clamp(x, key) : null;
    }
    ready = true;
    showSettings();
    text.focus();
})();
