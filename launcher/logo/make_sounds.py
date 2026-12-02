"""Makes the launch animation's sounds with ElevenLabs and mixes them into intro.wav,
timed to the pictures (INTRO.md). Run from anywhere:

    python make_sounds.py --budget 120          # makes the missing sounds, then mixes
    python make_sounds.py --mix                 # mixes what is already made, spends nothing

The key comes from ELEVENLABS_API_KEY, or the file ~/.elevenlabs_key (the bare key or
an ELEVENLABS_API_KEY=... line). It is never printed. Sound effects cost about 11
credits a second; the run stops before passing --budget. Needs ffmpeg.
"""
import argparse, json, os, subprocess, sys, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
MADE = HERE / "sounds"
LENGTH = 3.8

# name, seconds, prompt, where it starts in the animation (s), how loud (dB)
CUES = [
    ("swell", 1.8, "rising synth swell, a soft warm pad that builds in brightness and pitch, cinematic logo intro, no drums, no voice", 0.15, -4),
    ("whoosh", 0.6, "fast airy whoosh sweeping upward into a hit, short and clean", 1.24, -2),
    ("impact", 2.0, "deep cinematic sub bass impact hit with a short bright sparkle on top, logo reveal, clean decaying tail", 1.84, 0),
    ("shimmer", 1.0, "glassy bright shimmer sparkle sweep, short, magical, clean", 2.20, -8),
    ("softhit", 1.5, "soft low distant boom, gentle, short", 2.24, 6),
]
CREDITS_PER_SECOND = 11


def key():
    k = os.environ.get("ELEVENLABS_API_KEY")
    if k:
        return k.strip()
    p = Path.home() / ".elevenlabs_key"
    if p.is_dir():
        files = [f for f in p.iterdir() if f.is_file()]
        p = files[0] if files else p
    text = p.read_text(encoding="utf-8").strip()
    for line in text.splitlines():
        if line.startswith("ELEVENLABS_API_KEY="):
            return line.split("=", 1)[1].strip()
    return text


def used(k):
    req = urllib.request.Request("https://api.elevenlabs.io/v1/user/subscription", headers={"xi-api-key": k})
    with urllib.request.urlopen(req, timeout=30) as r:
        s = json.load(r)
    return s.get("character_count"), s.get("character_limit")


def make(k, name, secs, prompt):
    body = json.dumps({"text": prompt, "duration_seconds": secs, "prompt_influence": 0.5, "model_id": "eleven_text_to_sound_v2"}).encode()
    req = urllib.request.Request(
        "https://api.elevenlabs.io/v1/sound-generation?output_format=mp3_44100_192",
        data=body, headers={"xi-api-key": k, "Content-Type": "application/json"}, method="POST")
    with urllib.request.urlopen(req, timeout=120) as r:
        (MADE / f"{name}.mp3").write_bytes(r.read())


# Played twice: forwards as the name starts to move, backwards swelling into the hit.
EXTRA = [("whoosh", 1.62, -4, False)]


def mix():
    layers = [(name, at, db, name == "whoosh") for name, _, _, at, db in CUES] + EXTRA
    inputs, parts = [], []
    for i, (name, at, db, backwards) in enumerate(layers):
        f = MADE / f"{name}.mp3"
        if not f.exists():
            sys.exit(f"{f.name} is not made yet")
        inputs += ["-i", str(f)]
        ms = int(at * 1000)
        turn = "areverse," if backwards else ""
        parts.append(f"[{i}]aformat=sample_rates=44100:channel_layouts=stereo,{turn}volume={db}dB,adelay={ms}|{ms}[a{i}]")
    labels = "".join(f"[a{i}]" for i in range(len(layers)))
    graph = ";".join(parts) + f";{labels}amix=inputs={len(layers)}:normalize=0,alimiter=limit=0.8,volume=-1.5dB," \
        f"apad,atrim=0:{LENGTH},afade=t=out:st={LENGTH - 0.5}:d=0.5[out]"
    out = HERE / "intro.wav"
    subprocess.run(["ffmpeg", "-v", "error", "-y", *inputs, "-filter_complex", graph, "-map", "[out]",
                    "-c:a", "pcm_s16le", str(out)], check=True)
    print("mixed", out, out.stat().st_size, "bytes")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--budget", type=int, help="most credits this run may spend")
    ap.add_argument("--mix", action="store_true", help="only mix what is made")
    a = ap.parse_args()
    MADE.mkdir(exist_ok=True)
    if not a.mix:
        if a.budget is None:
            sys.exit("say how many credits this run may spend: --budget N")
        k = key()
        before, limit = used(k)
        print(f"credits used this period: {before} of {limit}")
        spent = 0
        for name, secs, prompt, _, _ in CUES:
            if (MADE / f"{name}.mp3").exists():
                continue
            cost = round(secs * CREDITS_PER_SECOND)
            if spent + cost > a.budget:
                sys.exit(f"stopping: {name} would pass the budget ({spent} + {cost} > {a.budget})")
            make(k, name, secs, prompt)
            spent += cost
            print(f"made {name} ({secs} s, about {cost} credits)")
        after, _ = used(k)
        print(f"credits used this period now: {after} (this run: {None if after is None or before is None else after - before})")
    mix()


if __name__ == "__main__":
    main()
