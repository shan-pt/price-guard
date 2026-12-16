// Renders the explainer video from slides.html. Our own script; uses only Playwright + ffmpeg.
// Usage: node video/src/render.mjs [--preview]
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { mkdirSync, renameSync, writeFileSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

// Playwright is installed globally in the build machine (not a project dependency).
const { chromium } = createRequire(import.meta.url)('playwright');
const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, '..');
const tmp = join(here, '.build');
const preview = process.argv.includes('--preview');
// seconds per slide (captions need ~3 words/s)
const scenes = [['s1', 6], ['s2', 10], ['s3', 11], ['s4', 12], ['s5', 11], ['s6', 9], ['s7', 10], ['s8', 6]];

mkdirSync(tmp, { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
const url = pathToFileURL(join(here, 'slides.html')).href;
for (const [id] of scenes) {
  await page.goto(`${url}?s=${id}`);
  await page.screenshot({ path: join(preview ? out : tmp, `${preview ? 'preview-' : ''}${id}.png`) });
}
await browser.close();
if (preview) process.exit(0);

const list = [];
for (const [id, dur] of scenes) {
  const part = join(tmp, `${id}.part.mp4`);
  const fin = join(tmp, `${id}.mp4`);
  const fade = `fade=t=in:st=0:d=0.4,fade=t=out:st=${dur - 0.4}:d=0.4`;
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-framerate', '30', '-i', join(tmp, `${id}.png`),
    '-vf', `format=yuv420p,loop=-1:1,trim=duration=${dur},${fade}`,
    '-c:v', 'libx264', '-crf', '20', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-r', '30', part]);
  renameSync(part, fin);
  list.push(`file '${fin}'`);
}
writeFileSync(join(tmp, 'list.txt'), list.join('\n') + '\n');
const part = join(out, 'price-guard-explainer.part.mp4');
execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'concat', '-safe', '0', '-i', join(tmp, 'list.txt'),
  '-c', 'copy', '-movflags', '+faststart', part]);
renameSync(part, join(out, 'price-guard-explainer.mp4'));
rmSync(tmp, { recursive: true, force: true });
console.log('done');
