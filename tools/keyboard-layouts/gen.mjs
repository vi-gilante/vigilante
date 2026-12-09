// Writes crates/truekeys/data/layouts/<id>.tsv from the output of dump.ps1 (dump.txt beside it, or
// the path given). Run: node tools/keyboard-layouts/gen.mjs [dump.txt]
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dump = readFileSync(process.argv[2] ?? join(here, "dump.txt"), "utf8").split(/\r?\n/).filter(Boolean);
const out = join(here, "..", "..", "crates", "truekeys", "data", "layouts");

// id: [name, dump key, Windows layout id, scan codes read by place]
const LAYOUTS = {
  en: ["English (QWERTY)", "us", "00000409", []],
  fr: ["French (AZERTY)", "fr", "0000040C", ["10", "11", "1E", "2C"]],
  be: ["Belgian (AZERTY)", "be", "0000080C", ["10", "11", "1E", "2C"]],
  de: ["German (QWERTZ)", "de", "00000407", []],
  ch: ["Swiss (QWERTZ)", "ch", "00000807", []],
  es: ["Spanish", "es", "0000040A", []],
  it: ["Italian", "it", "00000410", []],
  pt: ["Portuguese", "pt", "00000816", []],
  uk: ["British (UK)", "uk", "00000809", []],
  nordic: ["Nordic (Swedish, Finnish, Danish, Norwegian)", "sv", "0000041D", []],
  usi: ["US International", "usi", "00020409", []],
};

const rows = {};
for (const line of dump) {
  const [name, scan, vk, ch] = line.split(" ");
  (rows[name] ??= []).push([scan, vk, Number(ch)]);
}
for (const [id, [name, key, klid, positional]] of Object.entries(LAYOUTS)) {
  const text = [
    `# ${name}. Windows layout ${klid}, read with MapVirtualKeyExW and ToUnicodeEx by tools/keyboard-layouts/dump.ps1.`,
    "# A layout is this table: add one here, list it in crates/truekeys/src/layouts.rs, and the tests cover it.",
    "# positional: scan codes whose key is read by its place (the English layout's letter is what the ini",
    "#   names), so the keys under the fingers on WASD stay there. Every other key is read as printed.",
    `name\t${name}`,
    `klid\t${klid}`,
    `positional\t${positional.join(" ")}`,
    "# scan (hex)\tvirtual key (hex)\tprinted character (hex code point, 0 = none or a dead key)",
    ...rows[key].map(([s, v, c]) => `${s}\t${v}\t${(c > 0 ? c : 0).toString(16).toUpperCase().padStart(4, "0")}`),
    "",
  ].join("\n");
  writeFileSync(join(out, `${id}.tsv`), text);
}
console.log("wrote", Object.keys(LAYOUTS).length, "layouts");
