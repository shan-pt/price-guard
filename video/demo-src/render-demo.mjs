// Renders the narrated demo video from scenes.html + timeline/audio made by tts.py. Our own script.
// Usage: node render-demo.mjs <audioDir> <outFile.mp4> [--preview <outDir>]
import { createRequire } from 'node:module';
import { spawn, execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, mkdirSync, renameSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const { chromium } = createRequire('/opt/npm-tools/node_modules/')('playwright');
const here = dirname(fileURLToPath(import.meta.url));
const [audioDir, outFile] = process.argv.slice(2);
const pi = process.argv.indexOf('--preview');
const previewDir = pi > 0 ? process.argv[pi + 1] : null;
const FPS = 30;
const TL = JSON.parse(readFileSync(join(audioDir, 'timeline.json'), 'utf8'));

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
await page.goto(pathToFileURL(join(here, 'scenes.html')).href);
await page.evaluate(tl => window.setTimeline(tl), TL);

if (previewDir) {
  mkdirSync(previewDir, { recursive: true });
  for (const s of TL) {
    const last = s.lines[s.lines.length - 1];
    for (const [tag, t] of [['full', Math.min(s.dur - 0.5, last.end)], ['mid', s.lines[Math.floor(s.lines.length / 2)].start + 0.9]]) {
      await page.evaluate(([id, t]) => window.show(id, t), [s.id, t]);
      await page.screenshot({ path: join(previewDir, `${s.id}-${tag}.png`) });
    }
  }
  await browser.close();
  process.exit(0);
}

const tmp = join(dirname(outFile), '.demo-build');
mkdirSync(tmp, { recursive: true });
const parts = [];
for (const s of TL) {
  const n = Math.ceil(s.dur * FPS);
  s.vdur = n / FPS;
  const part = join(tmp, `${s.id}.part.mp4`), fin = join(tmp, `${s.id}.mp4`);
  const ff = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', String(FPS), '-c:v', 'mjpeg', '-i', '-',
    '-c:v', 'libx264', '-crf', '20', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-r', String(FPS), part], { stdio: ['pipe', 'inherit', 'inherit'] });
  for (let f = 0; f < n; f++) {
    await page.evaluate(([id, t]) => window.show(id, t), [s.id, f / FPS]);
    const buf = await page.screenshot({ type: 'jpeg', quality: 92 });
    if (!ff.stdin.write(buf)) await new Promise(r => ff.stdin.once('drain', r));
  }
  ff.stdin.end();
  const code = await new Promise(r => ff.on('close', r));
  if (code !== 0) throw new Error('ffmpeg failed for ' + s.id);
  renameSync(part, fin);
  parts.push(`file '${fin}'`);
  console.log('scene', s.id, n, 'frames');
}
await browser.close();
writeFileSync(join(tmp, 'list.txt'), parts.join('\n') + '\n');
execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'concat', '-safe', '0', '-i', join(tmp, 'list.txt'), '-c', 'copy', join(tmp, 'video.mp4')]);
// audio: each scene padded to its exact video length, then joined
const ins = [], fl = [];
TL.forEach((s, i) => { ins.push('-i', join(audioDir, `${s.id}.wav`)); fl.push(`[${i}:a]apad=whole_dur=${s.vdur}[a${i}]`); });
const filter = fl.join(';') + ';' + TL.map((_, i) => `[a${i}]`).join('') + `concat=n=${TL.length}:v=0:a=1[a]`;
execFileSync('ffmpeg', ['-y', '-loglevel', 'error', ...ins, '-filter_complex', filter, '-map', '[a]', '-ar', '44100', '-ac', '2', join(tmp, 'audio.wav')]);
const part = outFile.replace(/\.mp4$/, '.part.mp4');
execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', join(tmp, 'video.mp4'), '-i', join(tmp, 'audio.wav'),
  '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '160k', '-shortest', '-movflags', '+faststart', part]);
renameSync(part, outFile);
console.log('done', outFile);
