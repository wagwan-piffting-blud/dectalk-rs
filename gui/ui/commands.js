// DECtalk's [:command] grammar as the DLL's command table has it, and the
// commands in a document that the engine would not carry out as written. A
// command it cannot read makes it say "command error" aloud, which is worth
// knowing before a long render.
//
// A bracket starting with ":" holds one or more commands, each started by
// ":" ([:nh :rate 300]). Names and keyword arguments are case-insensitive,
// and any unambiguous prefix of one stands for it ([:ra 300], [:punct all]).
// Arguments are separated by spaces or commas. Each command takes the
// argument slots its table entry lists (d a number, a a word, h hex, a
// trailing * repeats the pair before it); a missing argument is no error,
// one too many is.

"use strict";

const Commands = (() => {
    const NAMES = [
        ["rate", "d"], ["latin", "d"], ["name", "a"],
        ["np", ""], ["nb", ""], ["nh", ""], ["nf", ""], ["nd", ""], ["nk", ""], ["nu", ""], ["nr", ""],
        ["nw", ""], ["nv", ""],
        ["comma", "d"], ["cp", "d"], ["period", "d"], ["pp", "d"], ["volume", "add"], ["vs", "d"],
        ["index", "add"], ["error", "a"], ["phoneme", "aaa"], ["log", "aa"], ["mode", "aa"], ["say", "a"],
        ["punctuation", "a"], ["skip", "a"], ["pause", "d"], ["play", "a"], ["resume", ""], ["sync", ""],
        ["dial", "a"], ["tone", "dd"], ["pronounce", "aa"], ["pitch", "d"], ["define_voice", "ad*"],
        ["dv", "ad*"], ["debug", "h"], ["setv", "d"], ["loadv", "d"], ["gender", "a"],
    ];
    const SLOTS = new Map(NAMES);

    // The keyword tables the handlers look word arguments up in; a command
    // without one ([:play file], [:dial digits]) takes any word.
    const KEYWORDS = {
        name: ["paul", "betty", "harry", "frank", "dennis", "kit", "ursula", "rita", "wendy", "val"],
        volume: ["set", "up", "down", "lset", "lup", "ldown", "rset", "rup", "rdown", "sset"],
        index: ["mark", "reply", "query", "pause", "bookmark", "wordpos", "start", "stop"],
        error: ["ignore", "text", "escape", "speak", "tone"],
        phoneme: ["asky", "arpabet", "speak", "silent", "off", "on"],
        log: ["text", "phonemes", "types", "forms", "syllables", "outphon", "dbglog", "on", "off", "set"],
        mode: ["math", "europe", "spell", "name", "homograph", "citation", "latin", "table", "email",
               "on", "off", "set"],
        say: ["clause", "word", "letter", "filtered_letter", "line", "syllable"],
        punctuation: ["none", "some", "all", "pass"],
        skip: ["none", "email", "punct", "rule", "all", "cpg"],
        pronounce: ["alternate", "name", "primary"],
        gender: ["masculine", "neuter", "feminine"],
        dv: ["save", "sx", "sm", "as", "ap", "pr", "br", "ri", "nf", "la", "hs", "f4", "b4", "f5", "b5", "f7",
             "f8", "gf", "gh", "gv", "gn", "g1", "g2", "g3", "g4", "g5", "ft", "bf", "lx", "qu", "hr", "sr", "gs"],
    };
    KEYWORDS.define_voice = KEYWORDS.dv;
    // [:mode]'s first word is a feature and its second on/off/set (FUN_1c002890).
    const MODE_FEATURES = KEYWORDS.mode.slice(0, 9);
    const MODE_OPS = ["on", "off", "set"];

    // Commands that drive an audio device in the original; here they are read
    // and do nothing.
    const DEVICE = new Set(["play", "pause", "resume", "volume", "vs"]);

    // The entry `word` names: an exact match, else the only one it is a prefix of.
    function resolve(table, word) {
        const w = word.toLowerCase();
        if (table.includes(w)) {
            return w;
        }
        const hits = table.filter((t) => t.startsWith(w));
        return hits.length === 1 ? hits[0] : null;
    }

    const NAME_LIST = NAMES.map(([n]) => n);
    const isNumber = (s) => /^[+-]?\d+$/.test(s);

    // Every [: …] bracket: [{ start, end, body, closed, commands: [{ name, word, args }] }]
    function blocks(text) {
        const out = [];
        const re = /\[\s*(:[^\]]*)(\]|$)/g;
        let m;
        while ((m = re.exec(text)) !== null) {
            const commands = m[1].split(":").slice(1).map((seg) => {
                const words = seg.trim().split(/[\s,]+/).filter(Boolean);
                const word = words[0] || "";
                return { word, name: resolve(NAME_LIST, word), args: words.slice(1) };
            });
            out.push({ start: m.index, end: m.index + m[0].length, body: m[1], closed: m[2] === "]", commands });
        }
        return out;
    }

    // The slot argument k fills, or null past the last one.
    function slot(spec, k) {
        if (spec.endsWith("*")) {
            const pair = spec.slice(0, -1);
            return pair[k % pair.length];
        }
        return k < spec.length ? spec[k] : null;
    }

    // Why the engine would not carry out command `c`, or null.
    function problem(c) {
        if (!c.word) {
            return "an empty command";
        }
        if (!c.name) {
            const hits = NAME_LIST.filter((n) => n.startsWith(c.word.toLowerCase()));
            return hits.length > 1 ? `“${c.word}” could be ${hits.slice(0, 4).join(", ")}…` : `“${c.word}” is not a command`;
        }
        const spec = SLOTS.get(c.name);
        const table = KEYWORDS[c.name];
        if (spec === "a" && c.args.length === 0) {
            return table ? `[:${c.name}] needs one of ${table.join(", ")}` : `[:${c.name}] needs an argument`;
        }
        if (spec === "ad*" && c.args.length % 2 === 1 && resolve(table, c.args[c.args.length - 1]) !== "save") {
            return `[:${c.name} ${c.args[c.args.length - 1]}] needs a number`;
        }
        for (let k = 0; k < c.args.length; k++) {
            const a = c.args[k];
            const s = slot(spec, k);
            if (s === null) {
                return spec === "" ? `[:${c.name}] takes no arguments` : `one argument too many (“${a}”)`;
            }
            if (s === "d" && !isNumber(a)) {
                return `“${a}” is not a number`;
            }
            if (s === "h" && !/^[0-9a-f]+$/i.test(a)) {
                return `“${a}” is not a hex number`;
            }
            if (s === "a" && table) {
                const want = c.name === "mode" ? (k === 0 ? MODE_FEATURES : MODE_OPS) : table;
                if (!resolve(want, a)) {
                    return `“${a}” is not one of ${want.join(", ")}`;
                }
            }
        }
        return null;
    }

    // One line per command the engine would not carry out as written.
    function documentProblems(text) {
        const out = [];
        for (const b of blocks(text)) {
            const shown = text.slice(b.start, Math.min(b.end, b.start + 50)) + (b.end - b.start > 50 ? "…" : "");
            if (!b.closed) {
                out.push(`${shown} — no closing ]: the rest of the text is read as commands`);
                continue;
            }
            for (const c of b.commands) {
                const why = problem(c);
                if (why) {
                    out.push(`${shown} — ${why}; the engine says “command error” aloud`);
                } else if (DEVICE.has(c.name)) {
                    out.push(`${shown} — controls an audio device in the original; does nothing here`);
                }
            }
        }
        return out;
    }

    return { NAMES, KEYWORDS, resolve, blocks, problem, documentProblems };
})();

if (typeof module !== "undefined") {
    module.exports = Commands;
}
