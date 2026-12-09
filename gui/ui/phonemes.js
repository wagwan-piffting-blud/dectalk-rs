// DECtalk phonemic input: the codes the engine reads between [ and ] once
// [:phoneme on] is in effect, the rules it reads them by, and a readable
// respelling.
//
// Inside brackets the engine takes, case-insensitively, the longest code it
// knows (so "rr" is the vowel, and "shx" is "sh" plus a stray "x"), stress
// marks ' (primary) ` (secondary) " (emphatic), boundary marks, and <ms> or
// <ms,Hz> after a phoneme. Anything else ends the bracket there, takes the
// phoneme waiting for a <…> with it, and the engine says "command error in
// phoneme" aloud. A space is a word break after a vowel and nothing at all
// after a consonant, which is how codes that would otherwise run together are
// kept apart. `scan` agrees with the engine on 40,000 random bracket bodies.
// Every example below is a word the engine itself transcribes with that
// phoneme; kind "e" are allophones it substitutes on its own (hair -> er,
// full -> lx), and "o" codes it accepts but chose for no test word.

"use strict";

const Phonemes = (() => {
    // [code, kind, example, sound in example, respelling]
    // kind: v stressable vowel, r reduced vowel, c consonant, s syllabic,
    // e substituted by the engine itself, o other accepted code
    const inventory = [
        ["iy", "v", "see", "ee", "ee"], ["ih", "v", "sit", "i", "ih"], ["ey", "v", "say", "ay", "ay"],
        ["eh", "v", "bed", "e", "eh"], ["ae", "v", "cat", "a", "a"], ["aa", "v", "father", "a", "ah"],
        ["ay", "v", "my", "y", "y"], ["aw", "v", "now", "ow", "ow"], ["ah", "v", "cup", "u", "uh"],
        ["ao", "v", "law", "aw", "aw"], ["ow", "v", "no", "o", "oh"], ["oy", "v", "boy", "oy", "oy"],
        ["uh", "v", "book", "oo", "uu"], ["uw", "v", "food", "oo", "oo"], ["rr", "v", "bird", "ir", "ur"],
        ["yu", "v", "cute", "u", "yoo"],

        ["ax", "r", "about", "a", "uh"], ["ix", "r", "roses", "e", "ih"],

        ["p", "c", "pin", "p", "p"], ["b", "c", "bed", "b", "b"], ["t", "c", "ten", "t", "t"],
        ["d", "c", "den", "d", "d"], ["k", "c", "cat", "c", "k"], ["g", "c", "go", "g", "g"],
        ["ch", "c", "church", "ch", "ch"], ["jh", "c", "judge", "j", "j"], ["f", "c", "fan", "f", "f"],
        ["v", "c", "van", "v", "v"], ["th", "c", "thin", "th", "th"], ["dh", "c", "this", "th", "dh"],
        ["s", "c", "see", "s", "s"], ["z", "c", "zoo", "z", "z"], ["sh", "c", "she", "sh", "sh"],
        ["zh", "c", "measure", "s", "zh"], ["hx", "c", "hat", "h", "h"], ["m", "c", "me", "m", "m"],
        ["n", "c", "no", "n", "n"], ["nx", "c", "sing", "ng", "ng"], ["l", "c", "let", "l", "l"],
        ["r", "c", "run", "r", "r"], ["w", "c", "we", "w", "w"], ["yx", "c", "yes", "y", "y"],

        ["el", "s", "little", "le", "ul"], ["en", "s", "button", "on", "un"],

        ["ir", "e", "ear", "ear", "eer"], ["er", "e", "hair", "air", "air"], ["ar", "e", "car", "ar", "ar"],
        ["or", "e", "for", "or", "or"], ["ur", "e", "tour", "our", "oor"], ["lx", "e", "full", "ll", "l"],
        ["tx", "e", "button", "tt", "t"],

        ["rx", "o", null, null, "r"], ["dx", "o", null, null, "d"], ["q", "o", null, null, ""],
        ["df", "o", null, null, "d"], ["dz", "o", null, null, "dz"],
    ].map(([code, kind, example, sound, respelling]) =>
        ({ code, kind, example, sound, respelling, vowel: kind === "v" || kind === "r" || kind === "s"
            || ["ir", "er", "ar", "or", "ur"].includes(code) }));

    const byCode = new Map(inventory.map((p) => [p.code, p]));
    byCode.set("_", { code: "_", kind: "pause", respelling: "", vowel: false });
    const STRESS = new Set(["'", "`", "\""]);
    const BOUNDARY = new Set(["/", "\\", "-", "*", "#", "(", ")", ";", ",", ".", "?", "!", "+", "^", "~", "="]);

    // The bracket body as the engine reads it: [{ t: "ph"|"stress"|"mark"|"space"|"len", s, at }]
    // and where it gives up, if it does.
    function scan(body) {
        const out = [];
        let i = 0;
        while (i < body.length) {
            const c = body[i];
            if (/\s/.test(c)) {
                out.push({ t: "space", s: c, at: i });
                i++;
                continue;
            }
            if (STRESS.has(c)) {
                out.push({ t: "stress", s: c, at: i });
                i++;
                continue;
            }
            if (c === "<") {
                let j = out.length - 1;
                while (j >= 0 && out[j].t === "space") {
                    j--;
                }
                if (j < 0 || out[out.length - 1].t === "len") {
                    return { tokens: out, error: i, why: "a <…> has to follow a phoneme" };
                }
                const m = /^<\d*(,\d*)?(>|$)/.exec(body.slice(i));
                if (m && m[2] === ">") {
                    out.push({ t: "len", s: m[0], at: i });
                    i += m[0].length;
                    continue;
                }
                // the phoneme waiting for its <…> goes with it
                if (out[out.length - 1].t === "ph") {
                    out.pop();
                }
                if (m) {
                    // unclosed to the end of the bracket: dropped without a word
                    return { tokens: out, error: -1, why: null };
                }
                return { tokens: out, error: i, why: `“${body.slice(i, i + 8)}” is not <ms> or <ms,Hz> (no spaces)` };
            }
            if (BOUNDARY.has(c)) {
                out.push({ t: "mark", s: c, at: i });
                i++;
                continue;
            }
            const two = body.slice(i, i + 2).toLowerCase();
            const one = c.toLowerCase();
            const code = two.length === 2 && byCode.has(two) ? two : byCode.has(one) ? one : null;
            if (!code) {
                return { tokens: out, error: i, why: `“${body.slice(i, i + 2).trim()}” is not a phoneme` };
            }
            out.push({ t: "ph", s: code, at: i });
            i += code.length;
        }
        return { tokens: out, error: -1, why: null };
    }

    const codes = (body) => scan(body).tokens.filter((t) => t.t === "ph").map((t) => t.s);

    // Why the engine would not read this as written, or [] if it would.
    function problems(body) {
        const r = scan(body);
        if (r.error >= 0) {
            return [`${r.why}; the engine stops there and says “command error in phoneme”`];
        }
        if (!r.tokens.some((t) => t.t === "ph")) {
            return ["no phonemes"];
        }
        return [];
    }

    // Join two pieces so the engine still reads them apart: the longest-match
    // reading would fuse "r"+"rr" or "s"+"hx" into other codes. Only one-letter
    // codes can fuse, all of them consonants, after which a space is silent.
    function join(left, right) {
        if (!left) {
            return right;
        }
        const glued = left + right;
        const want = [...codes(left), ...codes(right)];
        const got = codes(glued);
        const same = got.length === want.length && got.every((c, k) => c === want[k]) && scan(glued).error < 0;
        return same ? glued : `${left} ${right}`;
    }

    // Rough syllabified respelling with stressed syllables in capitals:
    // "hx'ehlow" -> "heh-LOH"... A space after a vowel starts a new word.
    function respellWord(tokens) {
        const items = [];
        let stress = null;
        for (const t of tokens) {
            if (t.t === "stress") {
                stress = t.s;
            } else if (t.t === "ph") {
                const p = byCode.get(t.s);
                items.push({ p, stress: p.vowel ? stress : null });
                if (p.vowel) {
                    stress = null;
                }
            }
        }
        const nuclei = items.map((x, i) => (x.p.vowel ? i : -1)).filter((i) => i >= 0);
        if (nuclei.length === 0) {
            return items.map((x) => x.p.respelling).join("");
        }
        const starts = [0];
        for (let k = 1; k < nuclei.length; k++) {
            const gap = nuclei[k] - nuclei[k - 1] - 1;
            starts.push(gap >= 2 ? nuclei[k - 1] + 2 : nuclei[k] - gap);
        }
        return starts.map((start, i) => {
            const end = i + 1 < starts.length ? starts[i + 1] : items.length;
            let syl = "";
            for (let k = start; k < end; k++) {
                const p = items[k].p;
                syl += p.code === "ay" && k === start ? "eye" : p.respelling;
            }
            const s = items[nuclei[i]].stress;
            return s === "'" || s === "\"" ? syl.toUpperCase() : syl;
        }).join("-");
    }

    function respell(body) {
        const r = scan(body);
        const words = [[]];
        let prevVowel = false;
        for (const t of r.tokens) {
            if (t.t === "space" || (t.t === "mark" && t.s === "#")) {
                if (prevVowel || t.s === "#") {
                    words.push([]);
                }
                continue;
            }
            if (t.t === "ph") {
                const p = byCode.get(t.s);
                prevVowel = p.vowel;
                if (t.s === "_") {
                    words.push([]);
                    continue;
                }
            }
            words[words.length - 1].push(t);
        }
        return words.map(respellWord).filter((w) => w.length > 0).join(" ");
    }

    // Every phoneme bracket in a document: [ ... ] that is not a [:command],
    // with whether [:phoneme on] is in effect there. `on` follows each
    // [:phoneme ...] command's on/off.
    function elements(text) {
        const out = [];
        let on = false;
        const re = /\[([^\]]*)(\]|$)/g;
        let m;
        while ((m = re.exec(text)) !== null) {
            const inner = m[1];
            if (/^\s*:/.test(inner)) {
                for (const seg of inner.split(":").slice(1)) {
                    const words = seg.trim().toLowerCase().split(/[\s,]+/).filter(Boolean);
                    if (words.length && "phoneme".startsWith(words[0]) && words[0].length >= 2) {
                        for (const w of words.slice(1)) {
                            if (w === "on") {
                                on = true;
                            } else if (w === "off" || (w.length > 1 && "off".startsWith(w))) {
                                on = false;
                            }
                        }
                    }
                }
                continue;
            }
            out.push({
                start: m.index,
                end: m.index + m[0].length,
                body: inner,
                bodyStart: m.index + 1,
                closed: m[2] === "]",
                on,
            });
            if (m[0].length === 0) {
                re.lastIndex++;
            }
        }
        return out;
    }

    // Whether phoneme input is on at `pos`.
    function onAt(text, pos) {
        const before = text.slice(0, pos);
        const els = elements(before + "[]");
        return els[els.length - 1].on;
    }

    // One line per bracket the engine would not read as written.
    function documentProblems(text) {
        return elements(text).flatMap((el) => {
            const snippet = text.slice(el.start, el.end);
            const shown = snippet.length > 50 ? snippet.slice(0, 47) + "…" : snippet;
            if (!el.on) {
                // [Note] is text; a bracket with stress marks or <ms> was meant as phonemes
                return /['`"<]/.test(el.body) ? [`${shown} — phoneme input is off here, so it is read as letters`] : [];
            }
            const issues = problems(el.body);
            if (!el.closed) {
                issues.push("no closing ]: the rest of the text is read as phonemes");
            }
            return issues.length ? [`${shown} — ${issues.join("; ")}`] : [];
        });
    }

    return { inventory, byCode, scan, codes, problems, join, respell, elements, onAt, documentProblems };
})();

if (typeof module !== "undefined") {
    module.exports = Phonemes;
}
