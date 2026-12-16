# Synthesize narration.json line by line with Piper (pip: piper-tts) and write timeline.json.
# Usage: python3 tts.py <voice.onnx> <outdir>
import json, sys, wave, io, os, warnings
warnings.filterwarnings("ignore")
from piper import PiperVoice, SynthesisConfig
SPEAKER, GAP, LEAD, TAIL = 288, 0.45, 0.6, 0.9   # seconds: between lines, before first, after last
model, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
v = PiperVoice.load(model)
cfg = SynthesisConfig(speaker_id=SPEAKER, length_scale=1.08)
nar = json.load(open(os.path.join(os.path.dirname(__file__), "narration.json")))
timeline = []
for sc in nar["scenes"]:
    pcm, t, lines, sr = b"", LEAD, [], 22050
    pcm += b"\0\0" * int(LEAD * sr)
    for ln in sc["lines"]:
        b = io.BytesIO()
        with wave.open(b, "wb") as w:
            v.synthesize_wav(ln["say"], w, syn_config=cfg)
        b.seek(0)
        with wave.open(b) as w:
            sr = w.getframerate(); data = w.readframes(w.getnframes())
        d = len(data) / 2 / sr
        lines.append({"start": round(t, 3), "end": round(t + d, 3), "cap": ln["cap"]})
        pcm += data + b"\0\0" * int(GAP * sr)
        t += d + GAP
    pcm = pcm[: len(pcm) - 2 * int(GAP * sr)] + b"\0\0" * int(TAIL * sr)
    dur = len(pcm) / 2 / sr
    with wave.open(os.path.join(out, sc["id"] + ".wav"), "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(sr); w.writeframes(pcm)
    timeline.append({"id": sc["id"], "dur": round(dur, 3), "lines": lines})
json.dump(timeline, open(os.path.join(out, "timeline.json"), "w"), indent=1)
print("total %.1f s" % sum(s["dur"] for s in timeline))
for s in timeline: print(s["id"], s["dur"])
