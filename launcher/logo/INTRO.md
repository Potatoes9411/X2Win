# The launch animation

Played over the launcher when PLAY starts the game, 3.8 s. Timed after Opera GX's
startup (watched frame by frame at 25 fps, its sound measured every 20 ms); ours is
its own pictures and sounds.

What Opera GX does, and when its sound moves:

| Time | On screen | Sound |
|---|---|---|
| 0.00-0.16 | black | silence |
| 0.16-0.50 | a white spark streaks in from the top left | a soft mid tone (about 550 Hz) starts and swells |
| 0.50-1.04 | the spark orbits, drawing a faint red ring behind it | the swell keeps rising, about 1 dB every 40 ms |
| 1.04-1.44 | the ring closes; both rings light up | louder still, peaking at 1.36 |
| 1.44-1.68 | the rings hold, solid and bright | a plateau, its pitch creeping up (tension) |
| 1.68-1.80 | the ring shrinks and swings left in a blur; the name smears in from behind it | a whoosh: the pitch rises (530 to 730 Hz) |
| 1.84 | everything lands sharp | the impact: a deep hit (80 Hz), the loudest moment |
| 2.24-2.36 | "GX" fades in after the name | a second, lower hit (67 Hz) |
| 2.40-4.00 | hold | the low tail decays |

Ours, on the same beats (`launcher/src/intro.rs`, sounds in `intro.wav`):

| Time | On screen | Sound |
|---|---|---|
| 0.00-0.15 | black | silence |
| 0.15-0.55 | a cyan and a pink spark streak in from opposite corners | a synth swell starts |
| 0.55-1.25 | each spark sweeps across, drawing its palm leaf behind it (the X) | the swell rises |
| 1.10-1.45 | the sunset fades in behind the crossing; the glow builds | swell peaks |
| 1.45-1.65 | the X holds, breathing brighter | tension |
| 1.65-1.84 | the X shrinks and lifts; "X2Win" smears in from below in a blur | whoosh |
| 1.84 | lands sharp, a flash | the impact: a deep hit |
| 2.20-2.50 | a shine sweeps across the name | a shimmer and a soft second hit |
| 2.50-3.30 | hold, glow breathing | the tail decays |
| 3.30-3.80 | fade out to the launcher | |

The sounds are original, made with ElevenLabs sound effects by `make_sounds.py`
(`sounds/*.mp3`: a swell, a whoosh, a deep impact, a shimmer and a soft boom),
then mixed to the timeline into `intro.wav`, which the launcher carries inside it.
The whoosh is laid twice: forwards as the name starts to move, and backwards so it
swells into the hit. `python make_sounds.py --mix` re-mixes without spending credits.
launcher.ini `Intro=0` turns the animation off.
