# The model-splitting spike (spec 0017, stage 2)

One afternoon in the lab decides whether a model too big for any lab PC can run split
across all of them. The bar is fixed in the spec **before** the run; this folder holds the
tools, and these are the steps. Nothing here is part of the agent: the spike uses
llama.cpp's own programs, on a lab cut off from the school network.

## What you need

- The lab's PCs, their switch, and the lab disconnected from the school network
  (`rpc-server` has no authentication; its README says never to run it on an open
  network).
- One PC you may power off during a run.
- The MacBook (32 GB) for the reference run.
- llama.cpp, the same release on every machine (Windows: the `win-cpu-x64` zip from its
  GitHub releases; macOS: `brew install llama.cpp` or the same release).
- The model: Qwen3-30B-A3B (Apache-2.0) as GGUF, at Q4_K_M (~18.6 GB) for the reference
  and at the quantisation `plan.py` says fits (likely Q3_K_M, ~14.7 GB) for the lab. Fetch
  it once at home onto a USB drive; check its SHA-256 against the model card.
- Python 3 on the laptop that drives the run (no packages needed).

## Steps

1. **Free RAM.** On each lab PC, with the agent installed, run `swarm-agent info` and save
   its output as `info/<the PC's IP address>.txt` on the laptop.
2. **Plan.** `python3 plan.py --model-gb 14.7 --layers 48 info/*.txt` says whether the model
   fits with 25 % of each PC's RAM left for the system, how many layers each PC takes, and
   the `--rpc` and `--tensor-split` flags. If it says DOES NOT FIT, that is already a
   result: write it down with the numbers and stop here (the bar is not met).
3. **Reference.** On the MacBook, with the internet off too:
   ```
   llama-server -m Qwen3-30B-A3B-Q3_K_M.gguf -np 16 -c 32768 --port 8080
   python3 measure.py --server http://127.0.0.1:8080 --label reference --suffix " /no_think" --out reference.json
   ```
   Use the same file as the lab. The Q4_K_M file, run the same way, shows how much the
   3-bit quantisation costs; keep that as `reference-q4.json`.
4. **Workers.** On each lab PC: `rpc-server --host 0.0.0.0 --port 50052` (Windows asks to
   let it through the firewall: allow it on the private network only).
5. **The head.** On one lab PC (or the laptop, if it is wired to the lab switch):
   ```
   llama-server -m Qwen3-30B-A3B-Q3_K_M.gguf --rpc <the list plan.py printed> \
     --tensor-split <the split plan.py printed> -np 16 -c 32768 --host 0.0.0.0 --port 8080
   ```
   Check with `llama-server --rpc … --list-devices` that the devices come in the order of
   the split (llama.cpp gives the split in its device order). Note how long loading takes
   and the network use meanwhile (Task Manager on the head): that is the setup cost.
6. **Measure.** From the laptop:
   ```
   python3 measure.py --server http://<head>:8080 --label lab --suffix " /no_think" --out lab.json
   python3 compare.py reference.json lab.json
   ```
   While it runs, read CPU and RAM on two or three PCs (Task Manager): the room left for a
   user.
7. **Fault test.** Start `measure.py --streams 16` again; during it, power off one PC. Then
   in another window:
   ```
   python3 measure.py --server http://<head>:8080 --until-recovered --reference reference.json --suffix " /no_think"
   ```
   and restart the head with that PC removed from `--rpc` and the split from `plan.py`
   run without its file. The script reports the seconds from the failure to the first
   answer again, and whether that answer is the reference's.
8. **Clean up.** Stop every `rpc-server`, reconnect the lab.

## The result

Copy into `docs/measurements.md` ("Model splitting, spike"): the date, the PCs and their
free RAM, the model file and its SHA-256, the load time, tokens per second at 1, 4 and 16
streams, the share of tokens identical to the reference, the recovery time, the CPU and
RAM left for a user, and **go or no-go** against the bar in spec 0017. A no-go is reported
as plainly as a go.

## Tests

`python3 -m unittest discover scripts/split-spike` tests the scripts against a stand-in
for llama-server; CI runs it.
