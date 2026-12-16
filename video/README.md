# Videos

## `price-guard-demo.mp4`: narrated demo

2:38 · 1920×1080 · 30 fps · male voice-over · captions burnt in.
Scenes: problem → three oracle "languages" → how Price Guard works → **live testnet readings** → attack simulation
(on-chain refusal) → one-call integration → prior art → quality → end.

Every on-chain number in it is real, from the 2026-12-16 testnet deploy (README "Testnet deployment"):
the three live BTC readings and the median $43,806.50, the `max_borrow` result $30,664.55, and refusal tx `90729a86…2fead`.
The attack scene uses the **demo mocks** (`BTC_DEMO`), and the video labels them that way on screen.

Voice: [Piper](https://github.com/rhasspy/piper) text-to-speech (`piper-tts` from PyPI, MIT) with the
**LibriTTS "high" voice, speaker 288**. LibriTTS is licensed **CC BY 4.0** (http://www.openslr.org/60/),
which allows commercial use with attribution. The attribution is also shown on the end screen.

Re-make it (needs Node + the Playwright package, ffmpeg, Python + `piper-tts`, and the voice file
`en-us-libritts-high.onnx` from the Piper v0.0.2 GitHub release):

```bash
python3 video/demo-src/tts.py /path/to/en-us-libritts-high.onnx /tmp/pg-audio          # voice + timeline.json
node video/demo-src/render-demo.mjs /tmp/pg-audio /tmp/prev.mp4 --preview /tmp/prev   # check stills
node video/demo-src/render-demo.mjs /tmp/pg-audio video/price-guard-demo.mp4          # full render (~4 min)
```

The script is in `demo-src/narration.json` (spoken text and captions) and the visuals are in `demo-src/scenes.html`.

## `price-guard-explainer.mp4`: older silent concept explainer

75 s, no audio, made before the multi-oracle version (it describes SEP-40 only). Kept for reference.
Re-render: `node video/src/render.mjs`.
