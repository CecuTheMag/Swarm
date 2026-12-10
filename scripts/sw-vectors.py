#!/usr/bin/env python3
"""Known answers for the sequence-alignment template (spec 0024), from an independent
implementation: Biopython's PairwiseAligner, local mode, with the template's scoring.

    docker run --rm -v "$PWD":/src -w /src python:3.14-slim \
      sh -c 'pip install -q biopython==1.88 && python3 scripts/sw-vectors.py > templates/sw/vectors.json'

Each case has a query, a database sequence, the best local score and where an optimal
alignment ends in each (1-based, inclusive; 0 and 0 for a score of 0). Where several
optimal alignments end in different cells, the expected end is the first of those cells
in row-major order (query position first), the kernel's rule; cases with too many
optimal alignments to list keep only the score. Deterministic: a fixed seed.
"""

import json
import random

from Bio import Align
from Bio.Align import substitution_matrices

DNA = "ACGT"
PROTEIN = "ARNDCQEGHILKMFPSTWYV"
BLOSUM62 = substitution_matrices.load("BLOSUM62")
PROTEIN_LETTERS = "".join(BLOSUM62.alphabet)  # the 24 of BLOSUM62

# Gap of length k costs open + k * extend (NCBI's convention); Biopython scores the first
# gap position with open_gap_score and each further one with extend_gap_score.
SCORING = {
    "dna": {"match": 2, "mismatch": -3, "gap_open": 5, "gap_extend": 2},
    "protein": {"matrix": "BLOSUM62", "gap_open": 11, "gap_extend": 1},
}


def normal(alphabet: str, seq: str) -> str:
    """The template's reading of a sequence: upper case; unknown letters as N or X."""
    seq = seq.upper()
    if alphabet == "dna":
        return "".join(c if c in DNA else "N" for c in seq)
    return "".join(c if c in PROTEIN_LETTERS else "X" for c in seq)


def dna_matrix():
    letters = DNA + "N"
    m = substitution_matrices.Array(alphabet=letters, dims=2)
    for a in letters:
        for b in letters:
            m[a, b] = 2 if a == b and a != "N" else -3
    return m


def aligner(alphabet: str) -> Align.PairwiseAligner:
    s = SCORING[alphabet]
    a = Align.PairwiseAligner()
    a.mode = "local"
    a.substitution_matrix = dna_matrix() if alphabet == "dna" else BLOSUM62
    a.open_gap_score = -(s["gap_open"] + s["gap_extend"])
    a.extend_gap_score = -s["gap_extend"]
    return a


ALIGNERS = {"dna": aligner("dna"), "protein": aligner("protein")}
MOST_ALIGNMENTS = 2000


def case(alphabet: str, query: str, target: str, note: str) -> dict:
    q, t = normal(alphabet, query), normal(alphabet, target)
    a = ALIGNERS[alphabet]
    score = int(a.score(q, t))
    out = {"alphabet": alphabet, "note": note, "query": query, "target": target, "score": score}
    if score <= 0:
        out.update(query_end=0, target_end=0)
        return out
    ends = set()
    for n, aln in enumerate(a.align(q, t)):
        if n >= MOST_ALIGNMENTS:
            ends = None
            break
        coords = aln.coordinates
        ends.add((int(coords[0][-1]), int(coords[1][-1])))
    if ends:
        out["query_end"], out["target_end"] = min(ends)
    return out


def mutate(rng: random.Random, letters: str, seq: str, rate: float) -> str:
    """A related sequence: substitutions, insertions and deletions at `rate` each."""
    out = []
    for c in seq:
        r = rng.random()
        if r < rate:
            out.append(rng.choice(letters))
        elif r < 2 * rate:
            continue
        elif r < 3 * rate:
            out.append(c)
            out.append(rng.choice(letters))
        else:
            out.append(c)
    return "".join(out)


def main() -> None:
    rng = random.Random(24)
    cases = [
        # Wikipedia's example uses other scores; these are the template's.
        case("dna", "TGTTACGG", "GGTTGACTA", "short DNA"),
        case("protein", "HEAGAWGHEE", "PAWHEAE", "Durbin et al.'s example"),
        case("dna", "A", "A", "one letter, match"),
        case("dna", "A", "C", "one letter, mismatch: score 0"),
        case("dna", "NNNN", "NNNN", "N matches nothing"),
        case("protein", "XXXX", "XXXX", "X against X scores -1"),
        case("dna", "acgtacgt", "ACGTACGT", "lower case is upper case"),
        case("protein", "MKV*LA", "MKV*LA", "stop codon letter"),
        case("dna", "ACGTRYKM", "ACGTNNNN", "IUPAC letters read as N"),
        case("protein", "MKVJOULA", "MKVXXULA", "J and O read as X"),
        case("dna", "AAAAAAAAAA", "AAAAAAAAAAAAAAAAAAAA", "repeats: ties"),
        case("dna", "ACGTACGTTTTTTTTTACGTACGT", "ACGTACGTACGTACGT", "a long gap"),
        case("protein", "WWWWW", "PPPPP", "nothing in common"),
    ]
    for alphabet, letters, extra in (("dna", DNA, "N"), ("protein", PROTEIN, "BZX*")):
        for i in range(30):
            n = rng.choice([5, 20, 60, 150, 300])
            q = "".join(rng.choice(letters) for _ in range(n))
            if i % 5 == 0:
                q = "".join(c if rng.random() > 0.05 else rng.choice(extra) for c in q)
            if i % 2 == 0:
                t = mutate(rng, letters, q, rng.choice([0.02, 0.08, 0.15]))
                flank = lambda k: "".join(rng.choice(letters) for _ in range(k))
                t = flank(rng.randint(0, 40)) + t + flank(rng.randint(0, 40))
                note = "related, with flanks"
            else:
                t = "".join(rng.choice(letters) for _ in range(rng.choice([5, 40, 200, 400])))
                note = "unrelated"
            cases.append(case(alphabet, q, t, note))
    blosum = [[int(BLOSUM62[a, b]) for b in PROTEIN_LETTERS] for a in PROTEIN_LETTERS]
    scoring = dict(SCORING, blosum62={"letters": PROTEIN_LETTERS, "rows": blosum})
    print(json.dumps({"scoring": scoring, "cases": cases}, indent=1))


if __name__ == "__main__":
    main()
