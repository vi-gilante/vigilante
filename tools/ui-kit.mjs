#!/usr/bin/env node
// Regenerates docs/ui-kit/: the story pictures (img/), the token pages and the gallery pages, from the code.
//
//   node tools/ui-kit.mjs                  run the story tests, rewrite docs/ui-kit/
//   node tools/ui-kit.mjs --check          run them into a temp folder; fail if docs/ui-kit/ is stale or a
//                                          component has no heading in overlay.md / launcher.md
//   node tools/ui-kit.mjs --from <dir>     skip cargo; use the output of an earlier VIGILANTE_UIKIT_DIR run
//
// The stories are Rust tests (`uikit_stories` in vg-gpu, `kit_stories` in the launcher), so the pictures are what the
// real layout and raster / GDI code draw. This script only compresses them and writes the markdown tables.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const docs = path.join(root, 'docs', 'ui-kit');
const args = process.argv.slice(2);
const check = args.includes('--check');
const fromAt = args.indexOf('--from');
const from = fromAt >= 0 ? path.resolve(args[fromAt + 1]) : null;

// ---- PNG --------------------------------------------------------------------------------------------------------
const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type), data]);
  const sum = Buffer.alloc(4);
  sum.writeUInt32BE(crc(body));
  return Buffer.concat([len, body, sum]);
};
/** rgb: w*h*3 bytes, top row first. */
function encodePng(w, h, rgb) {
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 3 + 1)] = 0;
    rgb.copy(raw, y * (w * 3 + 1) + 1, y * w * 3, (y + 1) * w * 3);
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(w, 0);
  head.writeUInt32BE(h, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', head),
    chunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}
/** Recompress a PNG the Rust tests wrote (8-bit RGB, filter 0, possibly stored blocks). */
function recompress(png) {
  let at = 8;
  let idat = [];
  let w = 0;
  let h = 0;
  while (at < png.length) {
    const len = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const data = png.subarray(at + 8, at + 8 + len);
    if (type === 'IHDR') {
      w = data.readUInt32BE(0);
      h = data.readUInt32BE(4);
      if (data[8] !== 8 || data[9] !== 2) throw new Error('expected an 8-bit RGB PNG');
    }
    if (type === 'IDAT') idat.push(data);
    at += 12 + len;
  }
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const rgb = Buffer.alloc(w * h * 3);
  for (let y = 0; y < h; y++) {
    if (raw[y * (w * 3 + 1)] !== 0) throw new Error('expected filter 0');
    raw.copy(rgb, y * w * 3, y * (w * 3 + 1) + 1, (y + 1) * (w * 3 + 1));
  }
  return encodePng(w, h, rgb);
}
/** A 32-bit bottom-up BMP, as the launcher tests write it. */
function bmpToPng(bmp) {
  const off = bmp.readUInt32LE(10);
  const w = bmp.readInt32LE(18);
  const h = bmp.readInt32LE(22);
  const rgb = Buffer.alloc(w * h * 3);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const s = off + ((h - 1 - y) * w + x) * 4;
      const d = (y * w + x) * 3;
      rgb[d] = bmp[s + 2];
      rgb[d + 1] = bmp[s + 1];
      rgb[d + 2] = bmp[s];
    }
  }
  return encodePng(w, h, rgb);
}
const swatch = (r, g, b) => encodePng(24, 16, Buffer.from(Array.from({ length: 24 * 16 }, () => [r, g, b]).flat()));

// ---- running the stories ------------------------------------------------------------------------------------------
function cargo(dir, pkgArgs) {
  const r = spawnSync('cargo', ['test', ...pkgArgs, '--', '--test-threads=1', '--nocapture'], {
    cwd: root,
    env: { ...process.env, VIGILANTE_UIKIT_DIR: dir },
    stdio: 'inherit',
  });
  if (r.status !== 0) throw new Error(`cargo ${pkgArgs.join(' ')} failed`);
}

const surfaces = {
  overlay: { title: 'Overlay', ext: 'png', pkg: ['-p', 'vg-gpu', 'uikit_stories'] },
  launcher: { title: 'Launcher', ext: 'bmp', pkg: ['-p', 'vigilante', '--bin', 'vigilante', 'kit_stories'] },
};

/** Every file the docs folder should hold, as path -> Buffer | string. */
function build(src) {
  const out = new Map();
  for (const [name, s] of Object.entries(surfaces)) {
    const dir = path.join(src, name);
    const stories = JSON.parse(fs.readFileSync(path.join(dir, 'stories.json'), 'utf8'));
    const tokens = JSON.parse(fs.readFileSync(path.join(dir, 'tokens.json'), 'utf8'));
    for (const f of fs.readdirSync(dir).sort()) {
      if (!f.endsWith(`.${s.ext}`)) continue;
      const data = fs.readFileSync(path.join(dir, f));
      const png = s.ext === 'png' ? recompress(data) : bmpToPng(data);
      out.set(`img/${name}/${f.replace(/\.[a-z]+$/, '.png')}`, png);
    }
    // Token pages.
    let md = `# ${s.title} tokens\n\n<!-- generated by tools/ui-kit.mjs from the code: do not edit -->\n\n`;
    md += `Every value the ${name} UI may use. Change one in the code (\`${name === 'overlay' ? 'crates/vg-gpu/src/overlay/kit/tokens.rs' : 'apps/vigilante/src/launcher/theme.rs'}\`), run \`node tools/ui-kit.mjs\`, and commit the result.\n`;
    for (const group of [...new Set(tokens.map((t) => t.group))]) {
      md += `\n## ${group}\n\n| | Token | Value | Use |\n| --- | --- | --- | --- |\n`;
      for (const t of tokens.filter((x) => x.group === group)) {
        const hx = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(t.value);
        const m = hx ? [0, parseInt(hx[1], 16), parseInt(hx[2], 16), parseInt(hx[3], 16)] : /^rgb\((\d+),\s*(\d+),\s*(\d+)\)$/.exec(t.value);
        let cell = '';
        if (m) {
          const file = `swatch/${name}-${m[1]}-${m[2]}-${m[3]}.png`;
          out.set(`img/${file}`, swatch(+m[1], +m[2], +m[3]));
          cell = `![](img/${file})`;
        }
        md += `| ${cell} | \`${t.name}\` | \`${t.value}${t.unit && t.unit !== 'rgb' ? ' ' + t.unit : ''}\` | ${t.about} |\n`;
      }
    }
    out.set(`tokens-${name}.md`, md);
    // Gallery page: every story, in order.
    let g = `# ${s.title} gallery\n\n<!-- generated by tools/ui-kit.mjs from the code: do not edit -->\n\nEvery story the code draws. Pictures are ${name === 'overlay' ? "the game's own layout and raster code, at 2x" : 'the launcher\'s own GDI painting; the `-2x` file is the same at 200 %'}.\n`;
    for (const c of [...new Set(stories.map((x) => x.component))]) {
      g += `\n## ${c}\n`;
      for (const st of stories.filter((x) => x.component === c)) {
        g += `\n**${st.state}** (\`${st.id}\`, ${st.width} x ${st.height})\n\n![${c} ${st.state}](img/${name}/${st.id}.png)\n`;
      }
    }
    out.set(`gallery-${name}.md`, g);
    // The component list each surface page must describe.
    out.set(`.components-${name}.json`, JSON.stringify([...new Set(stories.map((x) => x.component))], null, 1) + '\n');
  }
  return out;
}

function missingHeadings(out) {
  const bad = [];
  for (const name of Object.keys(surfaces)) {
    const page = path.join(docs, `${name}.md`);
    const text = fs.existsSync(page) ? fs.readFileSync(page, 'utf8') : '';
    const heads = text.split('\n').filter((l) => /^#{2,4} /.test(l)).map((l) => l.replace(/^#+ /, '').trim().toLowerCase());
    for (const c of JSON.parse(out.get(`.components-${name}.json`))) {
      if (!heads.some((h) => h === c.toLowerCase() || h.startsWith(c.toLowerCase() + ' '))) bad.push(`${name}.md has no heading for the component "${c}"`);
    }
  }
  return bad;
}

const src = from ?? fs.mkdtempSync(path.join(os.tmpdir(), 'uikit-'));
if (!from) for (const s of Object.values(surfaces)) cargo(src, s.pkg);
const out = build(src);
if (!from) fs.rmSync(path.join(src), { recursive: true, force: true, maxRetries: 3 });

const problems = missingHeadings(out);
if (check) {
  for (const [rel, data] of out) {
    if (rel.startsWith('.components')) continue;
    const at = path.join(docs, rel);
    if (!fs.existsSync(at) || !Buffer.from(data).equals(fs.readFileSync(at))) problems.push(`docs/ui-kit/${rel} is stale: run node tools/ui-kit.mjs`);
  }
  if (problems.length) {
    console.error(problems.join('\n'));
    process.exit(1);
  }
  console.log(`docs/ui-kit is up to date (${out.size} generated files)`);
} else {
  for (const sub of ['img/overlay', 'img/launcher', 'img/swatch']) fs.rmSync(path.join(docs, sub), { recursive: true, force: true });
  for (const [rel, data] of out) {
    if (rel.startsWith('.components')) continue;
    const at = path.join(docs, rel);
    fs.mkdirSync(path.dirname(at), { recursive: true });
    fs.writeFileSync(at, data);
  }
  console.log(`wrote ${out.size} files under docs/ui-kit`);
  if (problems.length) console.warn('TODO in the docs:\n' + problems.join('\n'));
}
