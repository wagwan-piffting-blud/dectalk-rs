// Every voice at both rates speaks one line straight through the `speak`
// command, plus requests with the sliders moved; reports each WAV's size and
// duration as the webview's audio element sees it.
(async () => {
    const { invoke } = window.__TAURI__.core;
    const info = await invoke("info");
    const out = [{ voices: info.voices.map((v) => v.name), rates: info.rates }];
    const reqs = [];
    for (const rate of info.rates) {
        const ri = info.rates.indexOf(rate);
        info.voices.forEach((v, voice) => reqs.push({
            text: "Hello there, it's 3:45 PM.", rate, voice, wpm: 180, pitch: v.pitch[ri], range: v.range[ri] }));
    }
    reqs.push({ text: "Faster and higher.", rate: 11025, voice: 0, wpm: 300, pitch: 200, range: 150 });
    reqs.push({ text: "[:phoneme on] [hx'ehlow w'rrld]. [:tone 440,500]", rate: 8000, voice: 2, wpm: 180,
                pitch: info.voices[2].pitch[1], range: info.voices[2].range[1] });
    for (const req of reqs) {
        const r = { rate: req.rate, voice: info.voices[req.voice].name, text: req.text };
        const t0 = performance.now();
        try {
            const wav = await invoke("speak", { req });
            r.ms = Math.round(performance.now() - t0);
            r.bytes = wav.byteLength ?? wav.length;
            const url = URL.createObjectURL(new Blob([wav], { type: "audio/wav" }));
            const a = new Audio(url);
            await new Promise((res) => {
                a.onloadedmetadata = () => { r.duration = a.duration; res(); };
                a.onerror = () => { r.mediaError = a.error && a.error.code + " " + a.error.message; res(); };
                setTimeout(res, 3000);
            });
            URL.revokeObjectURL(url);
            r.notes = await invoke("notes");
        } catch (e) {
            r.error = String(e);
        }
        out.push(r);
    }
    return out;
})()
