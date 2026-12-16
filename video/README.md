# Explainer video

`price-guard-explainer.mp4` — 75 s, 1920×1080, 30 fps, captions burnt in, **no audio** (add a voice-over or music if you like).

It is a **concept explainer only**: 8 slides (problem → how it works → example → read paths → integration → safety).
The example slide uses made-up numbers and says so on screen. It shows **no on-chain results**; the live testnet
demo is recorded separately by the owner (see `../DEMO_SCRIPT.md`).

Re-render after editing `src/slides.html` (needs Node, the Playwright package and ffmpeg on the machine):

```bash
node video/src/render.mjs --preview   # writes video/preview-s*.png to check frames
node video/src/render.mjs             # writes video/price-guard-explainer.mp4
```
