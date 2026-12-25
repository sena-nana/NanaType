// Draw the widget pictures of the skins listed in art.js and pages.js as WebP.
//
//   node scripts/assets/skin-props-art/build.cjs [skin | skin/name ...]
//
// Development tool only: needs `rsvg-convert`, ImageMagick and `cwebp`.
const fs = require('fs'), os = require('os'), path = require('path'), vm = require('vm');
const run = require('child_process').execFileSync;
const BUILTIN = path.resolve(__dirname, '../../../crates/skin/builtin');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'skin-props-'));
const uri = file => 'data:image/webp;base64,' + fs.readFileSync(file).toString('base64');

const IMG = { fern: uri(path.join(__dirname, 'fern.webp')) };
// Lettering in a face the skins ship; the other pictures use the system's.
const conf = path.join(tmp, 'fonts.conf');
fs.writeFileSync(conf, `<?xml version="1.0"?><fontconfig><dir>${path.resolve(BUILTIN, '../fonts')}</dir><cachedir>${tmp}/cache</cachedir></fontconfig>`);
const lettering = { env: { ...process.env, FONTCONFIG_FILE: conf, PANGOCAIRO_BACKEND: 'fc' } };
const sheets = ['art.js', 'pages.js'].map(file => vm.runInNewContext(fs.readFileSync(path.join(__dirname, file), 'utf8') + ';({ JOBS, DEFS })', { IMG, Math }));
const wanted = process.argv.slice(2);
for (const { JOBS, DEFS } of sheets) for (const [name, [x, y, w, h, scale, art, lossless]] of Object.entries(JOBS)) {
  const [skin, file] = name.split('/');
  if (wanted.length && !wanted.includes(skin) && !wanted.includes(name)) continue;
  const svg = path.join(tmp, 'a.svg'), png = path.join(tmp, 'a.png'), out = path.join(BUILTIN, skin, 'props', file + '.webp');
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(svg, `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="${x} ${y} ${w} ${h}" width="${w * scale}" height="${h * scale}">${DEFS}${art()}</svg>`);
  run('rsvg-convert', ['--unlimited', svg, '-o', png], skin == 'sonnet' ? lettering : {});
  run('cwebp', ['-quiet', ...(lossless ? ['-lossless'] : ['-q', '88', '-alpha_q', '95']), png, '-o', out]);
  console.log(name, fs.statSync(out).size);
}
if (!wanted.length || wanted.includes('sakura')) {
  // The branch as it looks through the frosted part of the glass.
  const png = path.join(tmp, 'mist.png');
  run('magick', [path.join(BUILTIN, 'sakura/ornament.png'), '-channel', 'RGBA', '-blur', '0x11', png]);
  run('cwebp', ['-quiet', '-q', '80', '-alpha_q', '85', '-resize', '384', '132', png, '-o', path.join(BUILTIN, 'sakura/props/mist.webp')]);
}
