# 0051 — A lab in one afternoon

Status: built (27 December 2026); not yet tried on a real school computer

## Problem

A school's computer room is the best thing Рояк can be given: twenty equal computers, on
all day, used a few hours. Today it is also the hardest to add. The agent installs for one
user (spec 0022), and a lab computer has many: whoever installs it lends the computer only
while that person is signed in. Between lessons, when the room is empty and the screens
show the sign-in page, nothing computes. The administrator types a command with a code on
every computer, and the console does not say which of them failed or why.

## What

### 1. Installed for the computer, not for a person (Windows)

`swarm-agent install --machine`, run by an administrator, and the installer's machine-wide
variant, which does the same.

- It starts with the computer, before anyone signs in, and runs whoever is signed in or
  nobody.
- It runs as **Local Service**, Windows' account for programs that need little: it cannot
  open people's files, does not act in anyone's name on the network, and cannot change the
  computer. Its state is in `%ProgramData%\swarm-agent`, readable and writable only by it
  and by administrators, since the device's key is there.
- The program is in `%ProgramFiles%\Swarm Agent`, which students cannot change. Like any
  packaged copy it does not replace itself: a new version comes as an installer.
- One computer is one device in the console, whoever uses it, under the computer's name.

**Stepping aside.** Windows tells a program about the keyboard and the mouse only within
its own session, and this one is in none. So the tray icon starts in every session at
sign-in, with that person's rights, shows them that the computer is lent, and says over
the local address how long ago they did something and whether a program keeps the screen
on. The rules:

- nobody signed in: free;
- somebody signed in, and their icon reports: free after `--idle-minutes`, as today;
- somebody signed in and no report in the last 30 s (the icon was ended): in use. A
  missing answer never means "free".

A report may only make the computer busier: a false one does not take back a true one, and
no session speaks for another.

**Pausing.** On a person's own computer a pause lasts until it is taken back. Here the next
person did not ask for it: a pause from the local page or the tray holds until everybody
has signed out or the computer restarts, and the icon cannot be closed from its menu. The power can be changed only by an
administrator (with a new install) and by the network.

### 2. The code travels with the file

"Добави компютри" offers one download for Windows. Its **name** holds the network's code
(`Royak-7kq2m9xwpa.msi`); its bytes are the same for everyone, so a signature and a
published checksum stay valid. The installer reads the code from its own name. With a
parameter it needs no name: `msiexec /i Royak.msi JOIN=7kq2m9xwpa /qn` installs silently,
for a script or a group policy. Renamed and without a parameter, it stops before it
changes anything and says what is missing.

The code lets a computer join and nothing else, and the network's owner can replace it or
ask to approve new devices (spec 0010).

### 3. The page shows the room filling up

- Each computer appears by its name within seconds of being installed.
- The administrator may say how many are expected ("20"), and the page counts: 17 of 20.
- What went wrong, in words with what to do: waiting for approval; joined and has not
  computed; no longer connected; an old version.
- A computer somebody uses is not connected (spec 0022), and whoever installs it sits at
  it. So while it waits it says every five minutes that it is there, with a greeting that
  brings no work, and the page shows it as waiting, not as broken. This tells the network
  that the computer is in use, and only computers installed as a whole do it.
- A computer that cannot reach the site cannot say so there. `swarm-agent check --machine`
  on it tries the connection and says the reason, in both languages: the address is not
  found or does not answer, the school's filter puts its own certificate in between or
  stops the connection, the clock is wrong, the code is wrong or was replaced.

### 4. One page for the administrator

Printable, in both languages: what it does; what it cannot do; how much it uses; what it
sends and where; how to install one and many; how to check the file; how to remove it
from one and from many (`msiexec /x`), after which nothing is left.

## Not in this spec

Signing (needs a certificate the owner decides on; the page shows how to check the file by
its checksum until then), macOS and Linux for the whole computer, a domain-wide console.

## Acceptance criteria

1. On Windows, a silent machine-wide install with a code makes the device appear in that
   network with nobody signed in, and it computes.
2. The process runs as Local Service; an ordinary user can neither read the state folder
   nor change the program.
3. With a person at the keyboard it holds within 5 s; with their tray icon ended it holds.
4. The same file under a name with a code joins that network; under another name and with
   no parameter it changes nothing and says why.
5. Removal, silent too, leaves no task, folder or process.
6. The page counts computers as they come and names each of the four problems.
7. Someone other than us installs ten computers using only the page.

## How it is verified

- Unit tests: the two tasks' definitions, the code read from a file's name, the rule for
  several sessions and for a missing report, the page's words for every problem.
- CI on Windows: 1, 2, 4 and 5 with the real installer against a coordinator there, and
  the calls that list the sessions; 3 as a whole by hand, on a real computer.
- Playwright: the page as computers join, wait for approval and leave.
- By hand: one real Windows computer at home before the lab; criterion 7 in the lab.
