# swarm-agent

Swarm's native agent lends a computer to a Swarm network: a school lab, a team, or the
public network. It is the same as opening the worker page in a browser, as a program
that starts with the computer, uses every core and the graphics card, and steps aside
when someone sits down at it. Design and rules: [spec 0022](specs/0022-native-agent.md).

## Install

Download the package for your system from the project's releases. Each file has its
SHA-256 in `SHA256SUMS`.

| System | File | Then |
|---|---|---|
| Windows 10/11 | `swarm-agent-<version>-windows-x86_64.msi` | Double-click. It installs for your user only, without administrator rights, and adds `swarm-agent` to your PATH (open a new terminal). |
| macOS 12+ (Apple silicon and Intel) | `swarm-agent-<version>-macos-universal.pkg` | Double-click; it puts `swarm-agent` in `/usr/local/bin`. |
| Debian, Ubuntu | `swarm-agent_<version>-1_amd64.deb` (or `arm64`) | `sudo apt install ./swarm-agent_*.deb` |
| Fedora, RHEL, openSUSE | `swarm-agent-<version>-1.x86_64.rpm` (or `aarch64`) | `sudo dnf install ./swarm-agent-*.rpm` |
| Any Linux, or without a package | `swarm-agent-<version>-<system>.tar.gz` / `.zip` | Unpack and run `swarm-agent` from there. |

The installers are not signed yet. Windows SmartScreen says "Windows protected your PC":
choose **More info → Run anyway**. macOS says the package "cannot be opened because it
is from an unidentified developer": open **System Settings → Privacy & Security** and press **Open Anyway**.

## Or with the app

The desktop app „Рояк“ ([desktop/](../desktop/README.md), spec 0030) does the same from
a window: it joins the public network or a network by its code or link, installs the
service, and shows what the computer computes, per hour and per day, with the pause,
the power and the settings. It ships its own `swarm-agent`; its installers for Windows,
macOS and Linux are in [desktop/README.md](../desktop/README.md#install).

## Join a network

With the join code from the network's page in the console (the part after `/join/` in its
link):

```
swarm-agent install --join CODE
```

That registers the agent as a service of the user who runs it: it starts at log-in
(Windows, macOS) or with the session (Linux), runs at the lowest priority, and restarts
if it crashes. On Linux, `loginctl enable-linger` once lets it start at boot, before
anyone logs in.

Useful options (`swarm-agent install --help` lists them all):

| Option | Default | |
|---|---|---|
| `--join CODE` | the public network | The network to compute for. |
| `--when idle\|always` | `idle` | `idle` computes only after nobody has used the keyboard or mouse for `--idle-minutes`; `always` whenever the computer is on. |
| `--idle-minutes N` | 5 | |
| `--power P` | 75 | Share of the time to compute, in percent; the network's cap lowers it further. |
| `--battery-min P` | 30 | On battery, pause below this charge. |
| `--telemetry` | off | Send the network hourly counts of how free this computer was (only with `--join`). |
| `--cpu-only` | | Leave the graphics card alone. |
| `--model FILE` | | Write code with this language model (spec 0025): the first GGUF file of a model in `templates/code/catalog.json`. Its files are checked against the catalog's hashes once (a minute or two for 20 GB) and remembered. Needs llama-server and the Python sandbox. |
| `--llama-server FILE` | the pinned build | The llama.cpp server to run the model with; it must know the model's architecture (Qwen4 needs llama.cpp 1.1 or newer). Without it the agent fetches the build pinned in `templates/code/catalog.json` for its system once, from the coordinator (`/runtimes/`) or llama.cpp's release, checked by SHA-256, into its state folder. On an Intel Mac, which llama.cpp no longer builds for, it uses one beside the agent, else on the PATH. |
| `--image-model DIR` | | Draw pictures (spec 0028) with the image model of `templates/img/catalog.json` whose files are in this folder; they are checked by hash once, and the pinned stable-diffusion.cpp server for this system is fetched like llama-server. Only models whose tolerance between graphics cards was measured are in the catalog. |
| `--llama-arg ARG` | | One more argument for llama-server, repeatable, e.g. `--llama-arg=--n-cpu-moe --llama-arg=30` for a graphics card with little memory. |
| `--context TOKENS` | 8192 | Tokens of context in each of llama-server's two slots. Agent harnesses that chat through Рояк want more: Hermes Agent at least 65536 (spec 0027). |
| `--no-python` | | Do not check others' Python code (spec 0025). Otherwise the agent fetches CPython for WebAssembly once (16 MB) and runs tests in its sandbox: no files, network or real clock reach the code. On the public network only with community work allowed. |
| `--no-tray` | | No tray icon. |
| `--no-updates` | | Do not update itself. |
| `--no-heal` | | Do not heal itself (spec 0034): no checks, no actions, no reports. |
| `--ignore-metered` | | Compute on a metered connection too. |
| `--ignore-screen` | | Compute while a program keeps the screen on too: for a computer kept awake on purpose (Caffeine, Amphetamine). |

Install again with other options to change them.

## A computer room (Windows)

A computer many people share needs the agent for the whole computer, not for whoever
installed it ([spec 0051](specs/0051-a-lab-in-one-afternoon.md)). The network's page has an
installer for that, „Цял кабинет с Windows“, whose name holds the network's code. Run it as
an administrator, or silently on many computers:

```
msiexec /i "Royak-CODE.msi" /qn
msiexec /i Royak.msi JOIN=CODE OPTIONS="--idle-minutes 10" /qn
msiexec /x "Royak-CODE.msi" /qn
```

`OPTIONS` takes the options of `swarm-agent install`; the last line removes it, with its
settings. Without the installer, `swarm-agent install --machine --join CODE` does the same.

It starts with the computer, before anyone signs in, as Windows' account Local Service. It
computes while nobody is signed in, or nobody has touched the computer for five minutes. The
icon runs for everyone who signs in; if it is ended, the computer counts as in use. A pause
lasts until everybody has signed out, and only an administrator changes the power. A newer
installer goes over the old one; the computer stays the same device in the console.

If a computer does not appear on the network's page, run on it as an administrator:

```
"C:\Program Files\Swarm Agent\swarm-agent.exe" check --machine
```

## While it runs

Besides the rules above, it waits while a program keeps the screen on or runs full
screen (a film, a game, a presentation, a call), even with `--when always`, and on a
metered connection (a phone's hotspot, mobile data), unless `--ignore-metered`. A
program that keeps the screen awake all the time on purpose (GNOME's Caffeine, macOS's
Amphetamine) counts too, so the agent would never compute: `--ignore-screen` is for that.

A hexagon in the menu bar (macOS) or the notification area (Windows, Linux desktops)
shows the agent: filled while it computes, an outline while it waits, faint if the agent
is not running. Its menu says what the agent does and has **Пауза / Продължи**,
**Мощност** (25-100 %), **Отвори Рояк**, and **Затвори иконата** (the agent
keeps running; the icon comes back at the next log-in). It is `swarm-tray`, installed
with the agent and started at log-in by `swarm-agent install`. On GNOME, the icon needs
the "AppIndicator and KStatusNotifierItem Support" extension (Ubuntu has it already).

On macOS the menu's **Отвори Рояк** opens the app when it is installed, the status page
otherwise. `http://127.0.0.1:7710/` on the computer itself shows the same and more, with the same
buttons. The pause lasts until **Resume**, across restarts; the power stays as set.
`swarm-agent info` shows the cores, the memory, the graphics card and which kernels pass
their checks there.

## When something breaks

The agent checks itself every minute (spec 0034) and repairs what it recognises, with a
fixed list of actions that touch only its own files and processes:

| Fault | What it does |
|---|---|
| the graphics card fails 3 units within 10 minutes | computes on the processor until the next start; each failed unit is recomputed on the processor at once |
| the language model does not load for lack of memory | half the context, then no layers on the graphics card |
| the language model stopped or does not start | starts it again |
| the Python runtime is missing or damaged | deletes it and fetches it again, checked by its hash |
| under 1 GiB free where it keeps its state | deletes its own large logs and leftover downloads |
| no connection for 3 minutes while it may compute | connects again at once |
| a new version ends within two minutes at 3 starts in a row | goes back to the version kept beside it and does not take that one again |

After each action the same check runs again. When no rule recognises the fault, or the
rule did not help, the agent writes a short report (secrets, e-mail addresses and the
user's name removed) and asks a language model: its own, if it has one that works, else
one on another computer of its network, through the coordinator. The model may only pick
one of the actions above for that fault, or none and explain; it never writes commands.
The status page, the app's **Компютърът** and the network's **Здраве** in the console
show each fault, what was done, by whom, and whether it healed.

`SWARM_CHAOS_GPU_FAILS=3` makes the first three units on the graphics card fail, to see it
happen.

## Updates

An agent installed from the tarball or zip updates itself: every six hours it asks the
coordinator for a newer version, takes one only if it carries the project's signature,
checks every file, and restarts as the new version (the old one stays as
`swarm-agent.old`). One installed from a package shows a newer version on its status
page; update the package as usual. `swarm-agent update` says what the coordinator offers.
How releases are signed: [agent-updates.md](agent-updates.md).

## Remove

```
swarm-agent uninstall
```

stops the service and the tray icon and removes everything the agent keeps (its id,
settings, log). Then
remove the package as usual (Windows: Settings → Apps; Debian/Ubuntu: `sudo apt remove
swarm-agent`; Fedora: `sudo dnf remove swarm-agent`; macOS: `sudo rm
/usr/local/bin/swarm-agent /usr/local/bin/swarm-tray`). On Windows, removing the app also runs `swarm-agent
uninstall`.
