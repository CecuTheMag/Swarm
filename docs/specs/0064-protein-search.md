# 0064 — Which protein is this: a ready search

Status: built

## Problem

The swarm searches sequences exactly (spec 0024), but the person must bring two FASTA files. A biology class
has neither, and the results are names from a database and scores.

## What

„Познай белтъка“ in „Начало“:

1. **Choose a question.** Four are ready: a blood sample with one letter changed (sickle-cell anaemia), the
   relatives of the sperm whale, human haemoglobin among the animals, and insulin. Or paste letters of your own.
2. **Two prepared sets** from UniProt (release 2026_04, CC BY 4.0), chosen by the question:
   - all 20 429 reviewed human proteins;
   - haemoglobin (both chains), myoglobin, insulin and cytochrome c of about a hundred animals a class knows.
3. **The results** name the animals in the site's language, say how many letters are the same, and go to Excel.
   How two proteins line up is one click away, as before.

`scripts/protein-sets.py` makes the sets from UniProt's files; the site carries them compressed
(`web/static/proteins/`). The browser unpacks the chosen one and sends an ordinary `sw` job: the coordinator
does not change, and it keeps one copy of equal data. The share of equal letters comes from the alignment the
coordinator already computes on demand, asked for one hit after another once the search is over.

The page and the results credit UniProt, as the licence asks, and the page says that this is for learning and no
medical test.

## Acceptance criteria

1. The search answers every ready question rightly: the changed blood protein is haemoglobin beta with 146 of 147
   letters; the sperm whale's nearest are whales and dolphins; the chimpanzee's haemoglobin equals ours.
2. The sets fit the search's limits, and the script gives the same bytes each time.
3. Letters that are no protein are refused before the start, with the reason.
4. In every engine a question is answered from the page, by keyboard and on a phone too.

## How it is verified

1 and 2: Vitest with the real sets and the kernel the devices run; 3: Vitest; 4: Playwright with axe.
