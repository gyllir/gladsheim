# Install Gladsheim

Choose a pilot ZIP, use Nix or build from source. Try the offline review before
using a signed-in client. Run examples from the root of the ZIP or checkout.

## Start from a pilot ZIP

[Releases](https://github.com/gyllir/gladsheim/releases) carry one ZIP per system.

| System | File |
|---|---|
| Linux on x86-64, any distribution | `gladsheim-linux-x86_64-musl.zip` |
| macOS on Apple silicon | `gladsheim-macos-arm64.zip` |
| Windows 11 on x86-64 | `gladsheim-windows-x86_64.zip` |

You need Git 2.45 or later and Python 3.11 or later, on Linux also `unzip`. Check with
`git --version`. Even conversations without a project need Git for the
private workspace. Use a normal account and a private directory.

- Ubuntu 24.04 ships Git 2.43. Install a newer one from the
  [Git maintainers' PPA](https://launchpad.net/~git-core/+archive/ubuntu/ppa).
- macOS ships an older Python. Run `brew install git python`.
- On Windows install [Git for Windows](https://git-scm.com/download/win) and
  [Python](https://www.python.org/downloads/windows/) with both on PATH.

Download on Linux or macOS. Set `file` to the name from the table. On macOS
write `shasum -a 256` instead of `sha256sum`.

```sh
file=gladsheim-linux-x86_64-musl.zip
release=https://github.com/gyllir/gladsheim/releases/download/v0.1.0-beta.2
mkdir -m 700 gladsheim && cd gladsheim
curl -fLO "$release/$file" -fLO "$release/gladsheim-checksums.txt"
grep " $file\$" gladsheim-checksums.txt | sha256sum -c && unzip "$file"
```

On Windows 11 run in PowerShell

```powershell
$file = "gladsheim-windows-x86_64.zip"
$release = "https://github.com/gyllir/gladsheim/releases/download/v0.1.0-beta.2"
mkdir gladsheim; cd gladsheim
curl.exe -fLO "$release/$file" -fLO "$release/gladsheim-checksums.txt"
(Get-FileHash $file).Hash; Select-String $file gladsheim-checksums.txt
Expand-Archive $file .
```

The two digests must match. This finds a damaged download. To check that
GitHub built the ZIP from this repository, use the
[GitHub CLI](https://cli.github.com/). Version 2.46 from Debian 13 is too old,
2.107 works. With the downloaded signature you need no GitHub login.

```sh
curl -fLO "$release/gladsheim.sigstore.json"
gh attestation verify "$file" --repo gyllir/gladsheim --bundle gladsheim.sigstore.json
```

In PowerShell write `curl.exe` and `$file` without quotes.

The programs carry no Apple or Microsoft signature. A ZIP saved by a
browser is marked as downloaded, and the system may refuse to start the
program. The commands above avoid the mark. After checking the ZIP you can
also remove it with `xattr -d com.apple.quarantine gladsheim` on macOS or
`Unblock-File gladsheim.exe` on Windows.

Upgrading an existing installation? See [update or remove](#update-or-remove).
Now check the setup in the same directory. The demo uses scripted answers
and a temporary home.

On Linux or macOS run

```sh
./gladsheim doctor
PATH="$PWD:$PATH" python3 scripts/demo.py --tui
```

On Windows 11 run in PowerShell

```powershell
.\gladsheim.exe doctor
$env:Path = "$PWD;$env:Path"
python.exe scripts\demo.py --interactive
```

**Put the program on your PATH.** The other pages write `gladsheim` without a
path. On Linux add this line to `~/.profile`, on macOS to `~/.zprofile`,
with the directory you unpacked to:

```sh
export PATH="$HOME/gladsheim:$PATH"
```

On Windows run this once and open a new window:

```powershell
[Environment]::SetEnvironmentVariable("Path", "$PWD;" + [Environment]::GetEnvironmentVariable("Path", "User"), "User")
```

**Working copies.** Each room has its own copies of the repository. They are in
the folder `work` of the Gladsheim home and stay until you remove them. To keep
them on another disk, create a private directory and set `GLADSHEIM_WORK` to it in
the same place as PATH, before you start the engine.

**Ask your first question.** Answers from models need Claude Code or Codex CLI,
signed in with your own account. Run
`./gladsheim room --enable-native` (Windows `.\gladsheim.exe room --enable-native`).
In an open room press **Esc** first. Then press **o**, type the question and press **F7**. This checks both clients
and lists available profiles. Inside the list, **F2** jumps to Claude and
**F3** to Codex. If a client needs attention, its shortcut highlights
the next step. Enter on that line leaves the list open. Use the other
client's shortcut to continue. Confirm a profile with Enter or press Esc
to keep the previous choice. In the message field press **Enter** on Unix or **F2** on Windows to send. If a client needs sign-in, keep the draft open,
sign in from another terminal and press **F7** again. Your saved defaults
stay intact. For a manual room use `./gladsheim room` or `.\gladsheim.exe room`. A running engine keeps
its models, so run `gladsheim shutdown` first. You carry the question to an agent and its answer back, as the room says:

```sh
JOB=$(gladsheim prompt ROOM a --id-only)  # the turn
gladsheim prompt ROOM a                   # the text for the agent
gladsheim reply "$JOB" -                  # paste the answer, end with Ctrl-D
```

In PowerShell write `$JOB = gladsheim prompt ROOM a --id-only` and end with Ctrl-Z and Enter.

The client check reads local login status and model lists. An expired
session can still fail at the provider. If that happens, sign in again on
the named engine host. The turn stays ready and costs nothing. Start it again after signing in.
To let agents run tests, set up [virtual machines](reviews.md#run-commands-in-a-virtual-machine)
after your first question. This is optional.
For native clients read [what gets shared](sources.md#limit-what-you-share) first.
The rest of this guide assumes a source build or a binary on PATH.
The [operations skill](../skills/gladsheim-ops/SKILL.md) covers setup and recovery.
Run `gladsheim skill --operations` to print it. Saved as
`~/.claude/skills/gladsheim-ops/SKILL.md` or `~/.codex/skills/gladsheim-ops/SKILL.md`
it also lets your session [call in a second opinion](second-opinion.md#call-in-a-second-opinion-while-you-work).

## Update or remove

If the Mattermost bridge runs on this host, [use its rollout script](mattermost/setup.md#roll-out-a-new-build-on-the-host)
instead. It updates engine and bridge together.

Wait until no answer is running. Download the new ZIP and check it. Stop the engine, save its data and unpack the
new ZIP over the old one. If no engine was running, `shutdown` says so and the rest goes on. Set `file` and `release` as in the first section, with the new
version. On macOS write `shasum -a 256`.

```sh
cd ~/gladsheim
file=gladsheim-linux-x86_64-musl.zip
release=https://github.com/gyllir/gladsheim/releases/download/v0.1.0-beta.2
curl -fLO "$release/$file" -fLO "$release/gladsheim-checksums.txt"
grep " $file\$" gladsheim-checksums.txt | sha256sum -c && {
  gladsheim shutdown
  gladsheim backup "$HOME" && unzip -o "$file"
}
```

On Windows

```powershell
cd ~\gladsheim
$file = "gladsheim-windows-x86_64.zip"
$release = "https://github.com/gyllir/gladsheim/releases/download/v0.1.0-beta.2"
curl.exe -fLO "$release/$file" -fLO "$release/gladsheim-checksums.txt"
if (-not (Select-String "$((Get-FileHash $file).Hash)  $file" gladsheim-checksums.txt)) {
  "Download damaged, nothing was replaced."
} else {
  gladsheim shutdown
  gladsheim backup $HOME
  if ($LASTEXITCODE) { "Backup failed, nothing was replaced." } else { Expand-Archive -Force $file . }
}
```

Then start Gladsheim the way you did before, for example with `gladsheim room --enable-native`.
A failed backup names the reason, such as a room whose working copy is gone.

`backup` prints a digest, keep it with the copy. An older program may not read the
new database, so going back needs this backup. With several machines, a chat
bridge or running assignments [rehearse the upgrade](update.md) first.

To remove Gladsheim, stop the engine and run `gladsheim doctor --paths`. It shows where
your rooms, settings, downloaded sources and working copies are. Rooms from before
v0.1.0-beta.2 can have copies named `gladsheim-*` in the temporary directory. Then delete the program
directory and the line in your shell settings. The data and the folders `gladsheim-XXXXXX`
that `backup` created can go if you no longer need the history.

## Use Nix

The repository is a flake with the program and a development shell. The
build is checked on x86-64 Linux. If your Nix refuses flakes, add
`--extra-experimental-features "nix-command flakes"` after `nix`.

```sh
nix run github:gyllir/gladsheim -- doctor
nix profile install github:gyllir/gladsheim
```

The first command tries Gladsheim without installing it. The second puts
`gladsheim` on your PATH. Update it with `nix profile upgrade gladsheim`.
The package holds only the program. Git and, for project tests, Bubblewrap
come from your system. For the demo and the Mattermost bridge use a checkout.

```sh
git clone https://github.com/gyllir/gladsheim && cd gladsheim
nix develop
```

The shell has Rust, a C compiler, Git and Python 3 for the steps below and
for `bash scripts/check.sh`. To install the services on a host, follow the
[Mattermost setup](mattermost/setup.md#install-the-host-files).

A binary from Nix needs its store paths. Garbage collection removes them
unless a profile or a link made by `nix build` still points there. Copying
the binary alone does not keep them.

## Try it offline

Requires a recent stable Rust toolchain, a C compiler for bundled SQLite,
Git and Python 3 for the example. With Nix, enter the [development shell](#use-nix) first.

```sh
cargo build --locked
python3 scripts/demo.py
```

Run `python3 scripts/demo.py --tui` for a guided offline review.
The center shows the conversation and the next step. Wider terminals add
a workspace sidebar with participants and a guide explaining each step.
Use Tab or Shift-Tab to select an action and Enter to run it.
The `>` marker shows which action Enter will run. You can also click
an action or use its shortcut. Reveal both answers
with r, choose a or b to challenge one reviewer, then f to record a fix
or d to defer. Selecting a reviewer highlights their answer.
Press q to leave at any stage. The demo discards its temporary review on
exit. Regular `gladsheim attach` remains a read-only viewer.
Set `NO_COLOR=1` for monochrome output.

For a separate text walkthrough where you make the decision, run `python3 scripts/demo.py --interactive`.
Each menu takes a single key. Reveal the two answers together, choose who should recheck the boundary
case and decide whether to fix or defer. Press q at any prompt to leave
without recording a decision. Redirect stdout to save the resulting Markdown.

The demo uses a temporary repository and engine. Reviewer answers are scripted.
The text demo prints a Markdown decision. Both demos remove their temporary directory on exit.
No account, model, daemon installation or Docker is required.

### Windows 11 with PowerShell

**Experimental.** The [Windows check on 19 December](development/verification.md#windows-launch-and-console-checks)
confirmed that the executable launches on Windows 11 Pro. The offline demo
and a conversation with two held seats ran there. The Windows Server
console check also passed. Coverage of Git source management remains
partial, and two checkout recovery tests have known failures. Use
disposable test data. These checks cover no live provider calls.

To check an extracted pilot ZIP on Windows 11, run these commands from its
root in a regular PowerShell console with Git and Python 3 on PATH.
This check opens a temporary console and a manual engine with its own
data. It needs no model login.

```powershell
.\gladsheim.exe --version
python.exe scripts\check-windows-room.py .\gladsheim.exe
```

Record the Windows version, build stamp and result. `ROOM_OK` means the
script opened a chat, entered a two-line draft, reopened it, queued it
with F2, exited and checked the saved text. A failure at a later step can
still mean that the executable launched. Check the first failing step.

To try the demo from source, use a terminal with Cargo, the C build tools,
Git and Python 3 on PATH.
Run from the Gladsheim checkout in a private directory. Use your regular
account. The demo starts and stops its own engine.

```powershell
cargo build --locked
if ($LASTEXITCODE) { throw "Build failed" }
python.exe scripts\demo.py --interactive
```

Try `r`, then `b`, then `f` to reveal the answers, challenge the maintainer
and record a fix. The prompts and replies go to stderr. To save just the
decision, pipe stdout to `Out-File -Encoding utf8 -NoClobber decision.md`.

Windows PowerShell 5.1 changes umlauts and other special characters when it passes
text between programs. Run these lines first in every window where you save or pipe text:

```powershell
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$env:PYTHONUTF8 = 1
```

The [room examples](rooms.md#work-in-a-local-room) use POSIX shell syntax. PowerShell
does not know `<`. Write `Get-Content -Raw -Encoding utf8 proposal.md | gladsheim topic "Title" -`.

## Private local packages

Build the release binary with `cargo build --locked --release` on the target
or with a matching cross toolchain. Run
`python3 scripts/package.py BINARY TARGET EXISTING_DIRECTORY`. Supported labels are linux-x86_64-musl,
nixos-x86_64, macos-arm64 and windows-x86_64. The label is supplied by the
builder. Verify the architecture and run doctor on the intended system.
The native NixOS build references its store. Use the static musl binary
for a standalone Linux installation. Keep the printed archive digest
separately. Check SHA256SUMS after extraction and preserve executable bits.
The builder needs Cargo, Git and Python 3.11 or later.
These local ZIPs contain both skills. The builder signs them separately when a trusted key is available.

## Software bill of materials

Every package contains `sbom.cdx.json`, a
[CycloneDX 1.5](https://cyclonedx.org/docs/1.5/json/) inventory of the
dependencies in that build. For a binary you built yourself, run
`python3 scripts/sbom.py BINARY TARGET sbom.cdx.json` from the same commit.

| Entry | Content |
|---|---|
| `metadata.component` | Gladsheim with the SHA-256 of the binary, the commit, the target and the digest of `Cargo.lock` |
| `components` | Every crate for this target with version, license, package URL and the checksum from `Cargo.lock` |
| `sqlite` | The C library compiled into the binary, with a CPE for vulnerability scanners |
| `scope` | `required` for the program and its macros, `excluded` for crates that only run during the build |

The file has no timestamp or serial number, so the same commit, target and
binary give the same bytes. A commit ending in `-dirty` marks a build with
uncommitted changes. Scan the file with a tool of your choice, such as
`grype sbom:sbom.cdx.json` or `trivy sbom sbom.cdx.json`.

The inventory leaves out the Rust standard library, the system C library,
Python, Git, Bubblewrap, Docker Sandboxes and the Claude and Codex clients. The Mattermost
bridge uses only the Python standard library. The file lists what went into
the build. It makes no statement about known vulnerabilities.
