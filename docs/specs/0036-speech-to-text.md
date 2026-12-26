# 0036 — Speech to text on the swarm

Status: built and run on two computers with the real model (26 December 2026); phase 2 of
spec 0017

## Problem

A school records lessons, interviews and meetings, and nobody has time to type them.
Cloud services transcribe them well, but pupils' voices then leave the school. Рояк's
computers can do it: a recording is cut into pieces and every computer with a graphics
card transcribes some of them.

## What

**The template `asr`.**
- The console decodes the recording (whatever the browser can open: MP3, M4A, WAV, MP4…)
  to 16 kHz mono and cuts it at the quietest 300 ms between 18 and 28 s, so a word is
  seldom cut and nothing has to be stitched (spec 0017 planned an overlap; it is not
  needed). Silence at the edges is left out: Whisper makes words up for silence.
- A piece is sent as one G.711 μ-law byte a sample, 480 KB for 30 s, to
  `POST /api/networks/{id}/recordings`, which answers its SHA-256. The job names the
  pieces by hash, with where each starts. At most 540 pieces, about three hours.
- One unit is one piece: the device fetches the sound, checks its hash and transcribes it
  greedily with a whole Whisper model. The output is a language model's: the text, the
  tokens and each token's margin. The result is the text of every piece with its time;
  the console shows it as it fills and saves it as text or subtitles (`.srt`).
- Devices: browsers with WebGPU, not phones (spec 0017, "Computers only"). Native agents
  run no Whisper yet.

**Whose ears.** Private networks only: a recording goes to the computers that transcribe
it. The sound is deleted from the server within a minute of its job's end (done, failed or
stopped) or of the network's deletion, and after an hour if no job used it; the transcript stays. A backup taken while a
job runs holds its sound, encrypted (spec 0023), for the backup's 14 days. The sound is
served with `no-store`, so no cache keeps it. Blobs are shared by hash between networks, so
bytes another job keeps for good (a school) are not taken as sound, nor deleted as sound.

**Checking.** Two devices transcribe each piece and are compared by spec 0017's near-tie
rule. A device answers a known sentence when it loads the model
(`templates/asr/check.ulaw`) and takes no units if it hears something else. A model whose
arithmetic overflows gives an error, never a made-up answer.

## Choosing the model, by measurement

Bulgarian sentences of the FLEURS test set, 40 recordings of people reading, 928 words
([measurements](../measurements.md#speech-to-text-spec-0036)): whisper-base gets 62.5 % of
words wrong, whisper-small 35.8 %, large-v3-turbo 11.1 %. Only the last is of use, so it is
the catalog's model (MIT, 619 MB).

**The encoder computes in 32 bits.** With 16-bit floats it overflowed on King's NVIDIA card
for 1 recording of 40 and gave „!!!!…“, and honest answers of two cards parted outside the
near-tie rule. With the 4-bit weights and 32-bit arithmetic every recording is right on
both cards and 74 of 80 comparisons are identical, the rest near-ties.

## Acceptance criteria

1. A recording uploaded in the console becomes a transcript in its order, with times.
2. Two computers with different graphics cards agree on every piece under the near-tie
   rule.
3. A device that makes text up is outvoted.
4. The public network, a piece nobody uploaded and a piece over 30 s are refused.
5. Once the job ends its sound is gone from the server and the transcript is there.
6. The word error rate on Bulgarian speech is measured and shown to the user.

All met: 1, 2, 5 and 6 on the MacBook and King (19 of 19 pieces agreed), 3–5 in
`tests/networks.rs`, 1 in the browser test `e2e/speech.e2e.ts` with a tiny test model.

## Not in this spec

Who is speaking, live transcription from a microphone, translation, Whisper in the native
agent.

## Credits

The check sentence is recording 10490034083809892411 of FLEURS (Conneau et al., 2022,
Google; CC BY 4.0), converted to μ-law.
