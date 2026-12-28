# Three decisions on 31 January 2027

Each has its rule written before the measurement. What does not pass is hidden and described
as research, with its numbers. State on 27 December 2026.

| Decision | Rule | Known today | Still to measure | If nothing changes |
|---|---|---|---|---|
| AI images (spec 0028) | two different graphics cards agree, and wrong pictures are caught, on **new** prompts | **Measured, does not pass:** three cards agree on 36 of 36 pairs and another seed is caught 12 of 12 times, but one step fewer only 6 of 12 | nothing for the rule as written | hidden (it is now: the catalog has no real model) |
| One model across several PCs (spec 0017, stage 2) | all four: 25 % of each PC's RAM free; 2 tokens a second over 16 streams; 95 % of tokens as on one machine; back in 60 s after losing a PC | Fails the third: 77.5 % on one stream. The owner kept the bar on 10 December | speed and recovery in the school lab, as evidence only | not offered; the result goes in the documentation |
| Lab node (spec 0009) | only if the lab's internet is the limit | unknown | `docs/tests/lab-session.md`, "School network" | not built |

## Images: the run (27 December 2026)

Two cards are enough: King's RTX 4060 and the ThinkPad or the MacBook. The model's files are
already on them.

`scripts/image-gate.py` holds the 12 new prompts and the limit, both written before any picture
was drawn. The measure is the mean difference of two 64×64 grey copies divided by their mean
contrast (standard deviation). On the first prompts honest pairs reached 0.165 and another seed
started at 0.245, so the limit is **0.20**.

1. On one card draw every prompt, the same with another seed, and with one step fewer
   (`draw all`); on the other card the honest pictures (`draw honest`). Both with sd-server's
   choices fixed and without 16-bit arithmetic.
2. `compare` says how many pairs are on the right side of the limit. It passes only if all are.

MacBook M1 Max, ThinkPad (Radeon) and, on 28 December, King (RTX 4060), 12 new prompts; the wrong
pictures were drawn on the MacBook:

| Two pictures of | By contrast | On the right side of 0.20 |
|---|---|---|
| the same unit on two cards, all three pairs of cards | 0.004 to 0.134 | 36 of 36 |
| the same prompt, another seed | 0.371 to 1.119 | 12 of 12 |
| the same prompt and seed, one step fewer | 0.085 to 0.364 | **6 of 12** |

So a picture of something else is told from an honest one with room to spare, and a device that
skips one step of four, to save a quarter of the work, is caught half of the time. By the rule as
written it is a no. It would be a different rule, and the owner's to make, to accept pictures with
that weakness said beside them; the limit and the sd-server settings above would then go in the
catalog.

## In the lab

One visit answers the second and the third: `docs/tests/lab-session.md`. It needs the school's
permission, a few hours with the lab's switch isolated, and one PC that may be powered off.
