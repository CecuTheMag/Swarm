#!/usr/bin/env python3
"""The site's two prepared protein sets (spec 0064), from UniProt (CC BY 4.0).

    python3 scripts/protein-sets.py HUMAN.fasta.gz VERTEBRATES.fasta.gz

writes web/static/proteins/human.fasta.gz and animals.fasta.gz: the same input gives the same
bytes. Release 2026_04 was fetched from https://rest.uniprot.org/uniprotkb/stream with
format=fasta, compressed=true and these queries:

    reviewed:true AND organism_id:9606
    reviewed:true AND (gene:CYCS OR gene:CYC1 OR gene:HBA OR gene:HBB OR gene:MB OR gene:INS)
        AND taxonomy_id:7742
"""

import gzip
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEAD = re.compile(r">\w+\|(\w+)\|\w+ (.+?) OS=(.+?) OX=\d+(?: GN=(\S+))?")
# What the animals are compared by. Fragments and the odd relatives of a chain are left out.
KEPT = re.compile(r"(Hemoglobin subunit (alpha|beta)|Myoglobin|Insulin|Cytochrome c)(-[12](/2)?|-A/B|, somatic)?")


def records(path):
    head, letters = None, []
    with gzip.open(path, "rt", encoding="ascii") as lines:
        for line in lines:
            if line.startswith(">"):
                if head:
                    yield (*head, "".join(letters))
                match = HEAD.match(line)
                if not match:
                    sys.exit(f"not a UniProt header: {line!r}")
                head, letters = match.groups(), []
            else:
                letters.append(line.strip())
    yield (*head, "".join(letters))


def write(name, entries):
    path = ROOT / "web/static/proteins" / f"{name}.fasta.gz"
    text = "".join(f">{head}\n{letters}\n" for head, letters in sorted(entries))
    path.write_bytes(gzip.compress(text.encode("ascii"), 9, mtime=0))
    print(f"{path.name}: {len(entries)} proteins, {len(text)} bytes, {path.stat().st_size} compressed")


human, vertebrates = sys.argv[1:]
animals = json.loads((ROOT / "web/src/lib/proteins/animals.json").read_text())
write("human", [(f"{ac} {name}{f' ({gene})' if gene else ''}", s) for ac, name, _, gene, s in records(human)])
kept = [r for r in records(vertebrates) if KEPT.fullmatch(r[1]) and r[2] in animals]
write("animals", [(f"{ac} {name}, {animal}", s) for ac, name, animal, _, s in kept])
if unused := set(animals) - {r[2] for r in kept}:
    sys.exit(f"animals without a protein: {sorted(unused)}")
