#!/bin/sh
# A real search for the sequence-alignment template (spec 0024), from UniProt (CC BY 4.0):
# the reference proteome of Escherichia coli K-12 (UP000000625) as the database, and
# reviewed proteins of Bacillus subtilis 168 with given gene names as the queries.
#
#     sh scripts/sw-dataset.sh DIR
#
# writes DIR/ecoli.fasta and DIR/bsubtilis-queries.fasta. Not committed: the data are
# UniProt's, fetched when needed.
set -eu
dir=${1:?usage: sw-dataset.sh DIR}
mkdir -p "$dir"
api=https://rest.uniprot.org/uniprotkb/stream
curl -fsS --retry 6 --retry-delay 30 "$api?format=fasta&query=proteome:UP000000625" -o "$dir/ecoli.fasta"
sleep 10 # UniProt limits how fast one address may ask.
# Housekeeping proteins every bacterium has: their E. coli counterparts should come first.
genes="gapA groL dnaK recA rpoB tufA atpD fusA gyrB secA"
q=""
for g in $genes; do q="$q${q:++OR+}gene_exact:$g"; done
curl -fsS --retry 6 --retry-delay 30 "$api?format=fasta&query=(organism_id:224308)+AND+reviewed:true+AND+($q)" \
  -o "$dir/bsubtilis-queries.fasta"
grep -c '^>' "$dir/ecoli.fasta" "$dir/bsubtilis-queries.fasta"
