// The menus, the wrap/word/mode insertions and the Phoneme Builder, driven
// through the real controls; reports the text each step leaves behind.
(async () => {
    const $ = (id) => document.getElementById(id);
    const text = $("text");
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const out = {};

    out.voices = [...$("voice").options].map((o) => o.textContent);
    out.rates = [...$("rate").options].map((o) => o.textContent);
    out.menus = [...document.querySelectorAll(".menu > button")].map((b) => b.textContent);

    // Pick menu `title`, row whose label starts with `label`, with the text
    // and selection given.
    async function menu(title, label, value, s, e = s) {
        text.value = value;
        text.focus();
        text.setSelectionRange(s, e);
        const holder = [...document.querySelectorAll(".menu")].find((h) => h.dataset.title === title);
        holder.querySelector("button").click();
        await sleep(20);
        const row = [...holder.querySelectorAll("li button")].find((b) => b.textContent.startsWith(label));
        if (!row) {
            return `no row ${label}`;
        }
        row.click();
        await sleep(20);
        return text.value;
    }

    out.voiceWrap = await menu("Voice", "Harry", "Read this part as Harry please.", 5, 14);
    out.rateCaret = await menu("Rate", "Fast", "From here on.", 5);
    out.spellWord = await menu("Say As", "Spell out", "Call NASA now.", 7);
    out.alternate = await menu("Say As", "Alternate", "I read it.", 2, 6);
    out.punctWrap = await menu("Punctuation", "Read every mark", "Say (this), please.", 4, 11);
    out.silence = await menu("Pause", "Silence, ½ s", "Wait here", 4);
    out.silenceAgain = await menu("Pause", "Silence, 1 s", out.silence, out.silence.length);
    out.tone = await menu("Tone", "1050 Hz", "Alert", 5);
    out.dial = await menu("Tone", "Dial", "Call ", 5);
    out.dialSelected = text.value.slice(text.selectionStart, text.selectionEnd);

    // Builder: replace "hello" with a transcription made from the grid.
    text.value = "Say hello now.";
    text.setSelectionRange(4, 9);
    $("phonemesBtn").click();
    await sleep(20);
    const grid = (code) => [...document.querySelectorAll("#builder .grid button")]
        .find((b) => b.querySelector("b").textContent === code);
    const stress = (v) => document.querySelector(`#builder input[name=stress][value="${v}"]`).click();
    grid("hx").click();
    stress("");
    grid("eh").click();
    grid("l").click();
    stress("'");
    grid("ow").click();
    out.builderField = $("phField").value;
    out.builderReadsAs = $("readsAs").textContent;
    out.builderStatus = $("phStatus").textContent;
    $("phCommit").click();
    await sleep(20);
    out.builderInserted = text.value;

    // Re-open with the caret in the bracket: it edits that bracket.
    text.setSelectionRange(text.value.indexOf("hx") + 1, text.value.indexOf("hx") + 1);
    $("phonemesBtn").click();
    await sleep(20);
    out.builderEditing = [$("phField").value, $("phCommit").textContent];
    $("phField").value = "hx'ehlow";
    $("phField").dispatchEvent(new Event("input"));
    $("phCommit").click();
    await sleep(20);
    out.builderUpdated = text.value;

    // Codes that would fuse are kept apart: s then hx.
    $("phonemesBtn").click();
    $("phClear").click();
    grid("s").click();
    grid("hx").click();
    out.builderJoin = $("phField").value;
    $("phCancel").click();

    const check = (ph) => {
        $("phonemesBtn").click();
        $("phField").value = ph;
        $("phField").dispatchEvent(new Event("input"));
        const s = $("phStatus").textContent;
        $("phCancel").click();
        return s;
    };
    out.badCode = check("hx'ehlxo");
    out.badLength = check("hx'eh< 300 >low");
    out.goodHello = check("hx'eh<300>low");

    // Pre-flight dialog for commands and brackets the engine would not read.
    text.value = "Hello [:foo] there [:rate fast] [:phoneme on] [hx'eh lxo].";
    $("speakBtn").click();
    await sleep(50);
    out.confirmOpen = $("confirm").open;
    out.confirmBody = $("confirmBody").textContent;
    $("confirm").close("cancel");
    return out;
})()
