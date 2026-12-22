# Gladsheim

**Ask your agents in one room. Keep the record behind your decision.**

There are two ways to use Gladsheim. Both are complete, and both lead to
the same kind of room.

**Work with one agent and call in another when you need it.** You have
spent an hour on a problem with Claude. Now you want Codex to challenge one
assumption. [Ask with one command](#call-in-a-second-opinion-while-you-work) or tell
your session to do it. It keeps its context and tools, and nobody carries a
transcript between terminals.

**Put a question to several agents from the start.** Open a discussion or
reuse a [saved group](#reuse-a-group). For opinions formed without sight of
each other, start a [review](#choose-the-conversation) with fresh clients.
Gladsheim holds the answers until you reveal them.

Either way you can discuss the disagreement, ask for a check and record
what you decided, why and what remains open. Come back tomorrow to the
same question.

![Terminal room with one question, two differing answers from Claude and Codex and a follow-up being typed](docs/screenshots/conversation.png)

*Manual room with scripted replies. The two seats answered in turn, so the
second reply can refer to the first.*

[Try it offline](#try-it-offline) · [Get a pilot build running](#start-from-a-pilot-zip) ·
[Use Mattermost](integrations/mattermost/README.md#configure-on-a-linux-host-with-user-systemd) ·
[Follow the data](docs/data.md#what-leaves-the-machine) · [Understand the limits](docs/scope.md)
· [Glossary](GLOSSARY.md) · [Why it is built this way](docs/adr)

## Choose where to work

```mermaid
flowchart LR
    subgraph where["Where you ask"]
        terminal["Terminal"]
        chat["Mattermost thread"]
    end
    room(["Room<br/>shared history"])
    subgraph how["How you ask"]
        one["Ask one"]
        together["Discuss together"]
        review["Independent review<br/>answers hidden until you reveal them"]
    end
    subgraph who["Who answers"]
        sessions["Running sessions<br/>on seats"]
        fresh["Fresh clients"]
    end
    terminal --> room
    chat --> room
    room --> one
    room --> together
    room --> review
    one --> sessions
    one --> fresh
    together --> sessions
    together --> fresh
    review --> fresh
```

The room keeps the shared history. Each running session keeps its own
context and tools. [See what leaves the machine](docs/data.md#what-leaves-the-machine).
A discussion that starts in the terminal can continue in the Mattermost
thread of the same room.

One person owns the engine, its local data and the model accounts.
A room has one to eight seats. Two seats can use the same model.
Gladsheim handles turn order and records decisions without a model of its own.

| How you work | Where to start |
|---|---|
| Everything on one computer | [Open the terminal room](#work-in-a-local-room) on Linux or macOS. See [Windows 11 trial instructions](#windows-11-with-powershell). Press **o** to ask one participant, **g** to chat or **n** to review code. No chat server required. |
| You work with one agent and want a second opinion now | [Ask another agent with one command](#call-in-a-second-opinion-while-you-work) or let your session do it. The answer comes back to where you work. |
| Two agent sessions already know the project | [Give each a seat](#seat-a-running-agent-session) using the CLI. They keep their individual context and tools. Only what they contribute enters the shared discussion. |
| Mattermost is your only interface | [Set up the bridge once](integrations/mattermost/README.md#configure-on-a-linux-host-with-user-systemd) on a Linux host. Run the conversation from a private channel without opening the terminal UI. Start with `!glad help`. |
| The engine runs on another machine | [Open the room through herdr](#work-with-an-engine-on-another-machine). It stays open on the host when you disconnect. |
| Start locally and continue in chat | [Link the discussion](integrations/mattermost/README.md#continue-a-terminal-discussion-on-mobile) with **Shift+M** on the bridge host. Preview the history before posting it. Both interfaces use the same engine home. |

This development build is for trusted test inputs. Try the scripted demo
before enabling real clients. A **manual** engine starts no models.
**Native** mode can send prompts and project material through the signed-in
clients on the engine host. Other people invited to the private channel
can [read its history](integrations/mattermost/README.md#let-others-read-along).
Only the owner can direct the agents through the bridge.

## Try one disagreement

The [offline demo](#try-it-offline) asks whether this check rejects a job
when the last turn has already been spent.

```python
def allowed(remaining):
    return remaining >= 0
```

One reviewer says zero passes. The other says negative balances are rejected.
Both observations are true. Only one answers the question. In the source build,
run `python3 scripts/demo.py --tui` after building. Press **r** to
reveal the answers, **b** to ask the second reviewer to evaluate zero, then
**f** to record the proposed fix or **d** to defer. The demo changes no code.

| Before reveal | After reveal |
|---|---|
| [![Offline demo with both answers hidden until reveal](docs/screenshots/review-hidden.png)](docs/screenshots/review-hidden.png) | [![Offline demo after reveal: one reviewer discusses zero, the other negative balances](docs/screenshots/review-revealed.png)](docs/screenshots/review-revealed.png) |

For a real Git review in Mattermost, replace NAME with an approved project
and send `!glad source NAME Does the quota reject zero?`. Check the commit
on the card, approve it and use `!glad reveal` in the thread. Ask
`!glad b What does allowed(0) return?` there. [Record the outcome](integrations/mattermost/README.md#record-the-outcome-in-a-private-thread)
or [prepare an implementation and review](#assign-the-implementation-and-review).
You authorize work separately and control the final integration.

[Reuse a group](#reuse-a-group) · [Ask Forseti](#ask-forseti-who-should-join) ·
[Use a vault](#use-a-markdown-knowledge-base) · [Draft a decision](#draft-a-decision-from-selected-points) ·
[Trace a ticket](docs/data.md#start-with-one-ticket) · [Back up and restore](#back-up-and-restore-locally) ·
[Check the verification log](docs/verification.md)

## Choose the conversation

Use the CLI or terminal room locally. The only chat integration is the
[private Mattermost pilot](integrations/mattermost/README.md).

| Goal | Terminal room | Private Mattermost channel with conversation enabled |
|---|---|---|
| Discuss an idea | **g** | Start a new topic with `!glad chat Question` |
| Ask one profile | **o** | `!glad solo Question` uses A |
| Brainstorm | **i** | `!glad brainstorm Topic` |
| Find open points | **7** Waiting for me | `!glad inbox` → thread → `!glad waiting` |
| Reuse one to eight participants | **z** → saved name | `!glad groups`, then `!glad group Name &#124; Question` |
| Talk through code together | **Shift+G** in the project | Use `!glad repos`, approve the project card and ask your question |
| Get independent opinions on a commit | **n**, then **r** to reveal | `!glad source NAME Question`, approve, then `!glad reveal` in its thread |
| Follow up with everyone | Use **m** for the room order or **w** for one D20 round | Reply in the thread, or use `!glad d20 Question` there |
| Set the order for every later shared question | **O** cycles together, round robin and D20; the status column shows it | `!glad order round-robin`, `together` or `d20` in the thread |
| Check what is shared | **F6** in the draft | `!glad context` in the thread |

See [how to switch clients and where they differ](docs/surface-parity.md).

No clone yet? A [public snapshot](integrations/mattermost/README.md#download-a-public-commit-on-first-use)
can be downloaded after you check the full commit. A GitHub snapshot
contains only that revision. In the terminal, select the entry and check
the download prompt. In the private channel, send the configured link
with your question. A link alone never starts a download.

For a standalone terminal, create a private parent directory first and
preview the source, substituting your own values.

    gladsheim github-snapshot OWNER/REPO --repo /absolute/private/path/project --revision FULL_SHA --reserve-mib 128

Check the target, host and commit. Run the same command with `--approve HASH`
using the returned `approval` to save the checkout without starting models.
The reserve is a free-space check. The download has no size limit.
You can then open Gladsheim in that directory.

To add, update, pin, unpin or remove a repository, press **Shift+R** with
the command keys, also in an empty room, or choose **Repositories** after
**Ctrl+P**. No thread or draft is needed. The picker behind **n** or
**Shift+G** offers the same under **Manage repositories**, as does **F8** in
the question or repository field of a draft. The [repository guide](docs/surface-parity.md#updating-code-and-integrating-work)
explains which copies Gladsheim can change and how to do this from chat.

Starting outside a checkout? **G** and **n** offer the bridge's pinned
projects and recent repositories when available. Choose by name with
the arrow keys and Enter. In a draft, **F8** from the message or repository
field switches checkout and revision together. **F6** previews the commit.
The target checkout supplies the opening profiles, roles and limits. A value
you edited or a saved group takes precedence. Check the source beside each
profile before sending. You can correct an invalid path in the same draft.
Recent local paths use HEAD and do not grant chat access. Clear local
history by removing `recent-repos.json` in the engine home.

In a Git chat with round robin or D20, the second speaker sees the first
answer. Both get a copy of the selected commit with its history. Local edits stay out. In the
terminal, use Tab to change the speaking order, repository or revision.
Send from the message field with **Enter** on Unix or **F2** on Windows. Use **z** to save the pair.
Reusing it opens a fresh draft in the current directory. Check the revision
again before sending.

### Switch between the terminal and Mattermost

The bridge posts in English by default. Set `"language": "de"` in
[`room.json`](integrations/mattermost/README.md#connect-one-private-channel)
and restart the bridge for German. The terminal and command line stay English.
Both languages accept the German aliases. For example, `mehr`, `neu`,
`wechsel`, `punkte`, `vergleich` and `weiter` correspond to `extend`, `catch-up`,
`change-group`, `points`, `compare` and `continue`. You can still use
`teil`, `jetzt`, `lesbar`, `bis`, `ohne`, `ja`, `nein`, `frisch`, `frage`,
`kriterium`, `rot-grün`, `reihum`, `gleichzeitig` and `w20`.

In a linked room, press **?** or **F1** to see the matching `!glad`
commands beside the actions. This needs 80 columns. Use `!glad help all`
in Mattermost. A misspelled command gets a suggestion and starts no turn.

| Key | Owner's reply in the linked thread |
|---|---|
| **l** Limits | `!glad extend 20` or `!glad extend 24h` |
| **,** Catch up | `!glad catch-up` shows what is new and marks it as read |
| **;** Highlights | `!glad highlights` |
| **N** Names | `!glad name B Skeptic` |
| **2** Change group | `!glad change-group NAME` previews the published conversation for a saved group. Confirm to continue in the same thread. The old room stays intact. |
| **f** Ask C | `!glad c Question`. The letters A to H always name seats. |
| **r** Reply to author or **c** Cross-check | For answer 1 by A, use `!glad quote A 1.1` to ask A or `!glad quote B 1.1` to ask B. Then send `!glad ask Question`. |
| **h** Next question | `!glad guide NAME` |
| **j** Points, **1** Evidence history, **=** Compare revisions | `!glad points`, `!glad why`, `!glad compare` |
| **y** Reveal incomplete | `!glad reveal partial` asks for confirmation before marking unstarted opinions missing. |
| **y** Draft ADR | `!glad adr P1 P2` posts a draft. Omit the points for a decision without separate claims. |
| **e** Export or **4** Reader copy | `!glad export` or `!glad export reader`. Use the reader copy if the room contains private exchanges. |
| **K** Linked rooms | `!glad continue` |

[Continue a thread on the desktop](integrations/mattermost/README.md#continue-on-the-desktop)
with `/` to search, `.` for private notes and `m` to ask everyone.
A shared reply returns to its original Mattermost thread. On the bridge's
engine you can also start in the terminal. Press **Shift+M** in a finished
round, check the destination and messages, then Enter to share. For a Git
review, reveal the independent answers first. Sharing needs exactly one
channel pin matching both the original local checkout and the commit. Wait for
**Mattermost · linked** before continuing. This publishes the visible history
to the private channel and makes the discussion the current topic.
In Mattermost conversation mode, a closing phrase such as `Thanks!` or
`👍` starts no turn and takes no place in the queue. A follow-up question
or an answer to a pending question still counts. Use `!glad next Thanks`
to send a closing phrase to the participants.

The mobile watch command stays read-only. Separate engine homes do not sync.

### Work with an engine on another machine

Rooms live where the engine runs. An always-on host keeps them available
from every device, together with the Mattermost bridge if you use one.

**Recommended for the terminal room: [herdr](https://herdr.dev/tui/) with a
remote machine.** herdr is a terminal workspace manager for coding agents.
Its interface runs on your device, while the room runs in a pane on the
host. The room stays open when you close the laptop, and it sits next to the
agent sessions you run there. Save the host once, then open it in herdr's
sidebar.

```sh
herdr machine add HOST       # saves the SSH target, offers to set up herdr there
herdr --remote HOST          # or attach once without saving
gladsheim room               # in a pane on HOST
```

Set the engine's `GLADSHEIM_HOME` in that pane. The host needs SSH access
and herdr. A pane survives a dropped connection, but a reboot ends the room
client. Reopen it, the room itself is stored by the engine. See herdr's
guides to [machines](https://herdr.dev/docs/connecting-machines/) and
[remote sessions](https://herdr.dev/docs/persistence-remote/). Plain
`ssh -t HOST gladsheim room` works too, without keeping the room open.

A session on your own device can [ask for a second opinion](#call-in-a-second-opinion-while-you-work)
through the same host. The question travels on stdin, so no shell reads it.

```sh
printf %s "$Q" | ssh HOST gladsheim second - --client codex
printf %s "$Q" | ssh HOST gladsheim second - --client codex --approve CODE
```

`--repo` then names a checkout on the host. Commit and push first if the
answer depends on your latest work, and update that checkout.

## Start from a pilot ZIP

[Verify a signed internal package and rehearse rollback](docs/update.md)
before upgrading. The local packager also produces unsigned archives.
Compare their SHA-256 with a digest received through a trusted channel. Extract the archive into a private directory.
Use a normal account, Git supporting `git --no-lazy-fetch --version`
and Python 3.11 or later. Check `gladsheim compatibility` before setup.
Even conversations without a project need Git for the private workspace. Run the following in
that directory. The demo uses scripted answers and a temporary home.

On Linux or macOS run

```sh
./gladsheim compatibility
./gladsheim doctor
PATH="$PWD:$PATH" python3 scripts/demo.py --tui
```

On Windows 11 run in PowerShell

```powershell
.\gladsheim.exe compatibility
.\gladsheim.exe doctor
$env:Path = "$PWD;$env:Path"
python.exe scripts\demo.py --interactive
```

To ask your first question with a signed-in client, run
`./gladsheim room --enable-native` (Windows `.\gladsheim.exe room --enable-native`).
Press **o**, type the question and press **F7**. This checks both clients
and lists available profiles. Inside the list, **F2** jumps to Claude and
**F3** to Codex. If a client needs attention, its shortcut highlights
the next step. Enter on that line leaves the list open. Use the other
client's shortcut to continue. Confirm a profile with Enter or press Esc
to keep the previous choice. In the message field press **Enter** on Unix or **F2** on Windows to send. If a client needs sign-in, keep the draft open,
sign in from another terminal and press **F7** again. Your saved defaults
stay intact. For a manual room use `./gladsheim room` or `.\gladsheim.exe room`.
The client check reads local login status and model lists. An expired
session can still fail at the provider. If that happens, sign in again on
the engine host and check delivery before retrying.
For native clients read [what gets shared](#limit-what-you-share) first.
The rest of this guide assumes a source build or a binary on PATH.
The [operations skill](skills/gladsheim-ops/SKILL.md) covers setup and recovery.
Run `gladsheim skill --operations` to print it. Saved as
`~/.claude/skills/gladsheim-ops/SKILL.md` or `~/.codex/skills/gladsheim-ops/SKILL.md`
it also lets your session [call in a second opinion](#call-in-a-second-opinion-while-you-work).

## Try it offline

Requires a recent stable Rust toolchain, a C compiler for bundled SQLite,
Git and Python 3 for the example. On NixOS you can enter a development
shell with `nix shell nixpkgs#cargo nixpkgs#rustc nixpkgs#gcc nixpkgs#git nixpkgs#python3`.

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

**Experimental.** The [Windows check on 19 December](docs/verification.md#windows-launch-and-console-checks)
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
The commands below use POSIX shell syntax.

## Work in a local room

After building, open `gladsheim room` from a terminal. It starts a
manual engine if needed. Use `gladsheim attach` for a read-only viewer.

To work with signed-in local reviewers, run the following from the root
of the source checkout after building. Check your account terms and use trusted
test inputs. The engine runs as your OS user and can use local CLI sessions.

```sh
export PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH"
gladsheim room --enable-native
```

The header shows the connected engine's mode and, at the right, the build
of this window, for example `0.1.0 dd15387`. A `+` marks a build from
uncommitted changes. If the engine is another build, the header names
both. `gladsheim --version` and `!glad status` print the same stamp. A running engine keeps
its settings until shutdown. The flag cannot upgrade a running manual
engine. Reopen the same home with `gladsheim room`. Use `gladsheim shutdown`
to stop an idle engine. Your default home keeps conversations, groups and
profiles across restarts. Quitting the terminal drops unsent drafts. Logging
out of the OS can stop the engine. After signing in again, reopen the same
home and check outstanding deliveries before retrying. Use separate OS
accounts and private directories for separate users.

For an isolated pilot, choose a separate private
directory before the first start and reuse the same path each time.

```sh
export GLADSHEIM_HOME="$HOME/.gladsheim-pilot"
gladsheim room --enable-native
```

| I want to… | In the room |
|---|---|
| Start with the same people and settings | [**z** Groups](#reuse-a-group) |
| Check which replies the models will see | [**F6** Context](#limit-what-you-share) |
| Ask the whole group | [**m** Room order or **w** Roll D20](#move-from-review-to-discussion) |
| Check one paragraph and come back to it | [**c** Cross-check, then **j** Points](#revisit-a-single-claim) |
| See decisions across rooms | **7** Waiting for me |
| Read new replies after a break | [**,** Catch up](#return-to-a-conversation) |
| Review changed evidence | [**=** Compare revisions](#compare-evidence) |
| Save an open question without deciding | [**y** Draft ADR](#draft-a-decision-from-selected-points) |

**7** and `gladsheim waiting` list open and deferred points, open Forseti
decision steps, assignments that need you and blind reviews ready to reveal.
A review appears once all answers arrive. Press **r** in the room to reveal them.
In Mattermost the bridge mentions the owner once. `!glad inbox` links the
short room question and date to the thread. Answers stay hidden until reveal.
For a live overview, post `!glad board` in the channel. You can pin the
card. It links pending decisions, running rounds and assignments, and up
to five rooms finished in the last 24 hours. Updates are silent and at
most once a minute. Mentions continue. Repeat the command to move the
card or use `!glad board off` to stop it.

A deferred point can have a date. It stays visible. A decision appears
only when due. Due items come first from that date on the engine's local
calendar. Set **Revisit** in the terminal when deferring or deciding.
Use **7** and select a due decision to open the room, continue from the
decision or change the date. A blank date clears it.

    gladsheim defer ID 1 "Need a test" --revisit 2027-01-15
    gladsheim resolve ID 1 deferred "Need a test" --revisit 2027-01-15
    gladsheim decide ID "Keep the limit" "Load test" --revisit 2027-02-01
    gladsheim revisit ID 2027-03-01
    gladsheim revisit ID none

Use today or a later date. A date starts no turn and sends no message.
The export, ADR and `why` show dates with the decisions they belong to.
In a thread use `!glad defer P1 until 2027-01-15 | Reason` or
`!glad decide Decision until 2027-02-01 | Evidence`.

Each pending point shows its age. Assignments
include drafts, pauses, holds, uncertain starts and completed reviews awaiting
acceptance, even after a room decision. Select a room and press **!** for
Forseti or **8** for the assignment. Select a point to read its source and evidence. Esc goes straight back.
Enter offers options and explains the effect before you choose. Deferring
keeps the item visible. Confirming or rejecting removes that one point.
You can also record a request against the current assessment. Repeated
reasons stay together. The request names the responsible role locally.
It sends no messages and starts no work.

    gladsheim waiting
    gladsheim flag ID 1 environment "Need a Windows runner"
    gladsheim why ID
    gladsheim resolve ID 1 deferred "Waiting for runner access"

Use `environment` for the operator, `criterion` for the requester,
`scope` to request separate work and `defect` for an implementer with
evidence. The CLI returns up to 25 rooms per page. Pass `--after NEXT`
while `next` is present. Use `waiting ID` to stay in one room. Scripts
can pass `--guard HASH` from a point to `flag` or `resolve` to reject a
stale decision. The owner room does this automatically. Use `why` for
the short record and **y** to draft a separate ADR from selected claims.
Recorded reasons are part of the evidence available in a linked thread.

Press **/** or click **Search** above the sidebar to browse older reviews.
Search by title (first 256 characters), commit, UTC creation date or review ID.
The selected result previews its revision and an open or deferred point.
Open it with Enter. Esc returns to the same results and reopens the last
reading position when you select the thread again. Use / for a new search.
Press F5 after typing to include published replies and decisions. Editing the
query returns to quick filtering. `gladsheim search TEXT` prints matching IDs.
Tab cycles through current threads, open, closed, favorites and archive.
In `gladsheim attach`, search is read-only. In the owner room, use F2 to
rename, F3 to mark a favorite and F4 to archive or restore.
**Delete** removes a chat or brainstorm from this computer with all its
messages, after a confirmation where Keep is the default. There is no undo.
Reviews and rooms with a decision or an assignment stay; archive them
instead. Deletion waits for active clients, clients with unknown status
and unresolved deliveries. Cancelled turns do not block deletion. A Mattermost
thread stays in Mattermost; a later reply there is answered with “This room
was deleted. Your message was not sent.” and starts nothing. `gladsheim delete ROOM` does the
same without the confirmation.
Archiving hides the thread from the default picker and keeps its history.
It does not stop work. The original question stays intact. Use PgUp/PgDn to page,
Enter or a click to open, and Esc to return without changing the selection.
The sidebar shows up to seven nearby reviews. The picker loads summaries
when opened. Reopen it to refresh the results. In scripts, `gladsheim list`
returns the latest 50 reviews. Use `gladsheim browse` and pass the returned
`next` cursor to `gladsheim browse --before CURSOR` until it is null.

### Choose a starting point

Set `notifications = true` at the top of `config.toml` to watch the rooms
listed by the terminal. It alerts you when a turn or round finishes, a
running session [reports](#seat-a-running-agent-session), an assignment
becomes complete, held or uncertain, or a decision or answer needs you.
Alerts give only the occasion and the number of rooms waiting for you.
Opening a room clears it from that count. Existing activity is quiet at
startup. The displayed room alerts only for finished native replies and
reports. The terminal uses notify-send on Linux, Notification Center on macOS and a taskbar alert on Windows.
Over SSH it rings the terminal bell instead.

While a started client works, the room shows its current step, such as the
file it reads or the command it runs, and how long nothing was heard. In a
blind review only the number of steps and that time appear. The step is a
sign of life. Gladsheim does not store it; a linked Mattermost thread shows
it in its status post.

In an open room you can read an **Unfinished** answer under the seat as
Claude or Codex writes. The terminal shows up to six wrapped rows. Press
Esc to leave the input field, then **v** to read more. Scroll up to hold
your place. **End** follows the latest text.

The engine keeps the last 4,000 characters in memory until the turn ends.
A new text block replaces an earlier remark. Only the final answer enters
history, prompts, points and exports. `gladsheim show ROOM` includes the
unfinished text in `progress.partial` when the step is visible. Blind
reviews keep both hidden. `wait` keeps its completion report. `second`
and `delegate` print steps without the unfinished text.

In a linked Mattermost thread the current status shows a short extract.
The bridge splits long answers, reports and records into numbered posts.
It prefers paragraph breaks and repeats code fences across posts.
After delivery the status shows turns left, the next owner action and reported
context. See [what stays in the thread](integrations/mattermost/README.md#follow-a-round).

In the owner room press ? or F1 for the available actions. In config.toml,
add a [keys] table with e.g. F7 = "g" to make F7 open a chat. F7 through
F12 can alias action letters. The original bindings stay available.

| Key | Start with | What happens |
|---|---|---|
| **o** Ask one | One quick question. | One reply, with no second profile to fill in. |
| **g** Chat | “How do we welcome a new neighbour?” | Both answer together by default. Choose rotate or D20 for an ordered opening. |
| **i** Brainstorm | “Four friends, a rainy afternoon, no money. What could we do?” | Both build ideas together from the first message. |
| **t** Topic review | Paste a proposal and the question you want answered. | Both assess it independently. Press **r** to reveal their replies together. |
| **Shift+G** Git chat | “What changed since the last release?” | Both read a commit. Choose `rotate` (default), `d20` or `together`. |
| **n** Git review | Choose a repository and revision, then ask a question about the code. | Two independent reviews of the same commit. Press **r** to compare. |

Git chats and Git reviews import the entire repository at the chosen
commit, even if you start from a subdirectory. Other modes create private
Git checkouts containing only your opening text in `BRIEF.md`. These are
working directories under your own account. See [Codex file access](#codex-file-access).

### Ask Forseti who should join

In a new draft with native clients enabled, type your thought and press
**F5**. A goal is optional. For example, when comparing queues you might
care most about recovering messages after a restart. Tab lets you change
the moderator profile independently. Sending requests **one additional
model turn** in its own local thread. The request contains your thought,
the goal, the seat count and built-in role names. Gladsheim leaves out
attached documents, project files and history. Esc before sending costs
nothing. Esc while waiting returns to your draft and leaves the request
running.

Forseti replies with a plan, or first with one clarifying question:

```text
Order · together     Independent first voices.
A · Operations       Tests recovery.
B · Skeptic          Doubts the claim.
Guiding question     Which queue survives a restart?
```

Enter applies the order and roles and puts your thought with the guiding
question into the draft. Esc keeps the draft as it was and **F4** replaces
individual roles, including with your own. Reviewers and attachments stay
in place. A clarifying question takes only your answer. The second request
carries the thought for you and returns the plan. A reply that fits neither
form is shown as written and changes nothing. The advice thread remains
available in search. Its model does not replace your usual reviewer
defaults. Only sending the main draft starts the discussion. Skip F5 to
work without a moderator.

The same steps from the shell. Each line is one explicit call:

```sh
# 1. Ask for a plan. One model turn in its own thread. Note its id from the output.
gladsheim --send-id plan-1 --profile claude:sonnet:high --advice-goal "minimize data loss" \
  chat --budget 1 "Compare two queues"

# 2. Read the reply: a plan, one clarifying question, or "not usable".
gladsheim forseti THREAD

# 3. Only after a clarifying question: answer it once, then read the new thread.
gladsheim --send-id plan-2 --profile claude:sonnet:high --advice-goal "minimize data loss" \
  --clarified "Homelab or work?" "Homelab" chat --budget 1 "Compare two queues"

# 4. Start the conversation yourself with the plan's order, roles and message.
gladsheim --send-id start-1 --profile claude:sonnet:high --profile codex:YOUR_MODEL:high \
  --role Operations --role Skeptic chat --order together "Compare two queues

Which queue survives a restart?"

# 5. Later: one moderation turn by seat B after the latest reply, then its summary.
gladsheim --send-id sum-1 --profile codex:YOUR_MODEL:high --forseti \
  challenge ROOM b --shared-context --after JOB "focus on failover"
gladsheim forseti ROOM
```

`--advice-seats 5` plans for five participants. Step 2 prints the plan
with its `order`, `seats` and first `message`, ready for step 4. In step 5
the text after `JOB` is an optional focus, and `gladsheim forseti ROOM --job JOB`
reads an earlier summary.

In the private Mattermost channel, send `!glad advice B Compare two queues`.
Profile B plans in a separate thread and `!glad adopt` starts that plan.
Your ongoing discussion stays current. In an open thread, `!glad forseti B`
asks B for a summary with agreement, disagreement and missing evidence.
Both requests are optional. Each costs one reply.
[See how the two commands differ](integrations/mattermost/README.md#ask-forseti).

### Ask for one independent turn

Keep your Claude and Codex sessions in their seats. With native clients
enabled, you can bring in a moderator or check a claim even when every seat
is taken. A new client answers once in the same conversation. It gets no
seat or vote. Your original sessions can keep talking afterwards.

| In an open thread | Terminal room | Private Mattermost thread |
|---|---|---|
| Summarize the published discussion | **!** → **Independent moderator** | `!glad forseti fresh A` |
| Ask the next decision question | **!** → **Decide step by step** → **Independent moderator**. The room skips the last choice when all seats are taken. | `!glad step start fresh B` |
| Answer that question | **!** → **Answer the open decision step**, then a number or a few words | `!glad step 2` |
| Check an excerpt | **c**, Left/Right for the answer, **[** and **]** for the paragraph, **i** for a fresh reviewer | `!glad quote A 2.1` shows paragraph 1 of answer 2, then `!glad fresh Is this accurate?` |
| Include the original code | **Shift+I** in the excerpt picker | `!glad original A` before `!glad fresh Is this accurate?` |

In the terminal, **Ctrl+P** finds **Forseti** and **Cross-check**. **Tab**
edits the proposed model. In the channel A or B chooses a profile from this
thread. A fresh check receives the question and selected text. In a Git
review you can also send the pinned commit. The client's earlier session,
other answers and private notes stay out of the check. The reply is visible
in the room. To ask an existing participant instead, use **Enter** in the
excerpt picker or `!glad ask` in the thread. A participant in a running
session can remember its own history.

Cancel a draft with **Esc** or discard a channel selection with
`!glad cancel`. Both are free. If delivery is uncertain, check the thread
before retrying. **k** or `!glad unrequest` withdraws a pending one-off
request. A client that has already started can keep running and the turn
stays spent. Resume a paused room explicitly.

In a Git room, Forseti checks facts in the checkout before asking you
and cites the file and line. A fresh moderator only gets this access if
you enter `yes` in the form or add `--checkout` before `moderation`, `step`
or `answer` in `gladsheim voice`. The preview names the commit. This gives
read-only access to that snapshot and its Git history for one turn.

For scripts, preview the exact input first. Use a unique send ID and the
returned guard for the same request. Repeating that delivery starts nothing.

```sh
gladsheim voice ROOM --client PROFILE moderation "Focus on recovery"
gladsheim --send-id summary-1 voice ROOM --client PROFILE --guard HASH moderation "Focus on recovery"
```

Use `step "What comes first?"`, `answer 2` or
`check JOB --paragraph 1 "Can we reproduce this?"` in place of
`moderation "Focus on recovery"`. PROFILE is `provider:model:effort`.
For an independent check, `--template a` before `check` also copies A's
assigned role. A changed request or intervening turn requires a new preview.

### Decide step by step

After a few replies you can ask Forseti for only the next question you can
decide now. This is optional. The opening plan and the one-turn summary work
as before.

* **Terminal room:** press **!**. Below the seats, choose **Decide step by
  step**, then the moderator. Type your question or leave it empty to use the
  room's question. Ctrl+P, then Forseti, opens the same list.
* **Mattermost thread:** `!glad step start B` or
  `!glad step start B Which queue do we pick?`.
* **Command line:**
  `gladsheim --send-id s1 --profile PROFILE --step begin challenge ROOM b --shared-context --after JOB "Your question"`,
  then `gladsheim forseti ROOM` to read the step.

Each step shows one of three things:

* a decision: the question, what decides it, two to four numbered options, a
  recommendation and what it rests on. "No evidence cited apart from the
  moderator" means the recommendation is Forseti's own judgment.
* a missing fact that blocks every decision.
* a return to you, when nothing more can be decided or the same question came
  up again.

Answer with a number, an option's name, `ok` for the recommendation, or a
short text of your own. A number must match an option. An invalid number
leaves the question open and spends no turn. For a missing fact, give it or answer `unknown`. Your
answer is carried into the next step and changes what is asked. Earlier
answers are not asked again. A participant cannot add an answer to your
decision steps by quoting a request. Each step checks citations against
the point verdicts and source labels recorded when you asked.
The short answer `ok` takes the recommendation even if an option is named OK.

In a Mattermost conversation thread, a paragraph selected with `!glad quote`
takes priority. Next comes an open Forseti step. Reply with an option number,
`ok` or `yes` for the recommendation, or `no` for an option named Nein.
An invalid number shows the available numbers and starts nothing.
`stop` ends the step. Other messages follow the usual conversation rules.
Without an open step, even `2` is an ordinary message.

| Where | Answer | Stop |
| --- | --- | --- |
| Terminal room | **!**, then **Answer the open decision step** | type `stop` to close the step. Esc leaves it open |
| Mattermost thread | `!glad step 2`, `!glad step ok`, `!glad step your text` | `!glad step stop` |
| Command line | `--step answer` in place of `--step begin`, with the answer as text | `gladsheim forseti ROOM --answer stop` |

Limits and errors:

* Each step is one reply from the moderator's seat and counts against the
  conversation's remaining turns. Stopping closes the step in both the terminal and the thread.
  It sends nothing and costs nothing. With no turns left, press **!**
  and confirm **Stop** in the terminal.
  When no turn is left, your last answer comes back with what is settled.
* Nothing is decided for you. Record the decision yourself with **d** or
  `!glad decide Decision | Evidence`.
* A reply Forseti did not write in the expected form is shown as written,
  marked "Not usable". Answer `again` to ask once more, or stop.
* A wrong entry sends nothing: no step open, an unknown seat or an answer
  that does not fit only gets a hint.
* In Mattermost `!glad stop` still stops the whole thread. To end only the
  steps, use `!glad step stop`.
* Keep running sessions in place with **Independent moderator** or
  `!glad step start fresh B`. Each decision step receives the shared
  discussion and the source snapshots selected for the room. A one-off
  summary receives the published discussion alone by default. Add
  `--checkout` for read-only access to the pinned Git commit and history.
* A new question after `start` begins again. Without one, the steps continue
  from your earlier answers.
* The same question in different words is not recognized as a repetition.
* Starting from a bare question without a conversation is not offered on
  these surfaces yet. Open a chat first.

### Bring an existing project into the conversation

Suppose you want ideas for a product that already has a design document.
Press **i** and write “Which problem is still unsolved? Check the design
before proposing features.” While writing, open **F4** (or **Ctrl-O**).

1. Press **t** and choose **Idea workshop**. The first seat explores
   possibilities and the other tests them against a user's daily work.
   Use **Shift** with a seat letter from **A** to **H** to change its role.
   Lowercase **a**, **b** and **c** work too. **s** swaps roles A and B while
   keeping the same models, effort settings and speaking order.
2. Press **f** to select a file or vault note. Leave the line range empty
   for the whole file, or enter e.g. `12-35`. Check the preview and press
   Enter to attach it. Use **g** for one Git file at a specific commit,
   **r** for a previous conversation, or combine several sources.
3. Enter returns to your draft. Nothing has been sent yet. **Send** in the
   message field starts the conversation. Esc in setup undoes setup edits.
4. In an existing conversation, press **m** or **w**, then **F4** to change
   roles or sources from your next shared message onward. Press a source
   number to inspect it and Delete to drop it from future prompts. Earlier
   replies keep their original role labels.

For a public GitHub issue or pull request, press **u** in **F4**. Enter
`https://github.com/OWNER/REPO/issues/N` or `https://github.com/OWNER/REPO/pull/N`.
Gladsheim uses `curl` to read the public API without signing in. Check the
snapshot time and the quoted text before attaching it. The snapshot includes
the title, state, author, body and dated comments in order. A pull request
also lists changed files and line counts. Use the checkout for the diff.
Gladsheim reads up to three pages of 100 files and comments each. It cuts
at a line boundary and reports omissions. Paste private material yourself
only if you want to share it.

In [Mattermost](integrations/mattermost/README.md#bring-text-into-a-room),
use `!glad issue URL QUESTION` or `!glad source NAME --issue URL QUESTION`.
Attach up to four text files to your question. At the start they become
room sources. Later they go with one message only.

**h** offers a moderator question to the group. With no guide
selected, choose a sequence first. Edit the question and send it, or press
Esc to leave it untouched. Free messages do not advance the guide. Inside
F4, **m** changes the question sequence independently of the roles.
The guide uses configured questions and optional branches. It runs locally
without another model. Each question you send starts a full round.
The guide cannot evaluate answers, detect agreement or decide for you.

Press **2** to start with a different group of up to eight. Profiles use
keys a through h. Custom role instructions currently cover seats A through C.
Choose empty context or inspect a copy
of the published conversation. Edit the new profiles and roles before sending.

**Who receives what?** Attached snapshots go to all participants and
remain in subsequent prompts, including individual follow-ups. Only the
assigned participant gets their role instructions. Everyone sees role names.
A prior conversation contributes published opening answers, room
questions and replies (including mentions), and the decision if present.
Isolated checks, unreleased older exchanges, notes and original
attachments stay out of that import. Published text
may itself quote sensitive material. Check the preview and the recipients
before sending, especially when changing providers.

The local database retains snapshots. Removing one does not erase
history, model sessions or previous quotes. The limit is eight sources
and 64 KiB of selected UTF-8 text in total. Individual input files may be
up to 2 MiB. Sources do not update automatically. Reattach to refresh.
`gladsheim room-setup THREAD_ID` prints the active settings **including
source text** with likely secrets masked. The decision export lists source labels and SHA-256 digests.

### Limit what you share

Previews warn about likely secrets in the question, selected sources,
quotes and history sent to a new group. Check the count and up to five
`path:line kind` entries. Gladsheim looks for private keys, common
provider tokens, JWTs, passwords in URLs and random-looking literal
credentials. It detects only known forms, so silence proves nothing.

A preview hides matches with `[removed]`. Approval covers the warning
and **sends the original material**. Remove anything you want to keep
private and preview again. A plain message has no extra step.

While writing, press **F6** to inspect recipients, roles, source labels,
byte counts, the selected quote and shared history. The preview distinguishes
the temporary text brief from a project checkout. In an editable draft,
press **F4** there to select sources. Press **1** to **8** in the context
preview to read the exact attachment retained in the draft. This works
even if the file on disk has since changed. A Git preview resolves the selected
ref without cloning. A branch may move before you send. The material field
in the CLI show result identifies the supplied project commit, if any.
Read-only instructions leave other client capabilities unknown. Byte counts
describe text size. Before sending a group question, use Right to
omit older turns and Left to include them again. Enter keeps that selection
for subsequent messages when you send. Esc abandons the preview edits.
This controls the history supplied to fresh prompts. The opening brief,
checkout, earlier disclosures and existing provider sessions are separate.

All participants see shared sources. In an independent review, Gladsheim
withholds first drafts until reveal. In ordered rounds each speaker sees earlier
answers from that round. In a simultaneous round, those answers enter
the shared history for the next turn. A shared account, tool or external memory may expose data
outside Gladsheim. Review the committed revision with **F6**. If a note
is unavailable, Enter returns to your message without attaching it. To
remove an attachment, press **F4**, its number, Delete, then Enter.

For a new audience, open a **new** conversation, press **F4**, then **e**.
Choose the old thread and a published paragraph. Read it before attaching.
Only that paragraph is imported. The old title, other replies, files and
sessions stay behind. Check the proposed roles and recipients separately.
Later messages stay in their respective rooms.

### Reuse roles and models

Run `gladsheim doctor --clients` to check installed clients and compare
your effective project or home profiles with the current model lists.
Discovery can contact the provider through the installed CLI. It sends
no task. An unlisted model may be an alias, and a listed model may still
fail at launch. Plain `doctor` skips client calls.

For a new home, run `gladsheim setup`. It checks Claude and Codex sign-in
via the installed clients and lists compatible profiles. No review starts.
Enter the numbers for the seats in order, or press Enter to cancel.
The wizard never overwrites an existing configuration.

Use `gladsheim configure` to edit the file in `VISUAL` or `EDITOR` (an executable
path). Save and close to validate the draft. Invalid edits leave the current
configuration intact. An empty home starts with a commented example.

Run `gladsheim configure --project` inside a Git checkout for a separate
project configuration. The first edit starts from your home defaults.
The `sources` directory stays in the home configuration. The engine checks
a guide against the project settings selected by the command line.
The full override lives in your private home under a hash of the canonical
Git root. Launch the room there or in a subdirectory. Moving the project
changes the key. A checked-in configuration cannot set your profiles.

Run `gladsheim defaults` in that checkout to see the configured seats,
turns, hours and source for new conversations. Use `--global` to compare
the home settings, or `--repo PATH` from elsewhere. The composer labels
configured seats with their source. An empty seat can still use a previous
selection in the TUI. A saved group or a manual change can override the
suggestion. Follow-ups keep the profiles used in that room.

To remove the entire project override, run `gladsheim configure --project --reset`
from the checkout, or `gladsheim defaults --reset --repo PATH` from anywhere
(the composer shows this next to a seat that follows project settings). In
Mattermost `!glad defaults reset NAME` does the same for an enabled project. This archives the project file in your Gladsheim home and
restores home settings including knowledge access and roles. Review those
settings before sharing material. To change only the profiles, use
`gladsheim configure --project`. Set `[limits]` in the same file to control
the composer and [shared Mattermost defaults](integrations/mattermost/README.md).
The low-level `new`, `topic` and `chat` CLI commands keep their own flags
and never start native clients merely because profiles exist.

There is no required setup file. The built-in templates are
[Architecture, Idea workshop, Challenge a proposal, Requirements and rules and Diagnosis](src/presets.toml).
Use `gladsheim new "Why does startup fail?" --template Diagnosis` for two
independent rankings of three to five possible causes. Each comes with a
prediction and the cheapest check that could disprove it. Establish the
cause before proposing a fix. The **Security** role checks access and data
exposure. **Documentation** checks the README, help and examples for drift.
For your own roles, questions and optional defaults, adapt
[examples/config.toml](examples/config.toml) in your Gladsheim home as
`config.toml`. This is `$GLADSHEIM_HOME` if set, otherwise
`~/.gladsheim` on Unix or `%LOCALAPPDATA%\.gladsheim` on Windows.
A minimal example for new topic reviews follows.

```toml
[defaults]
topic = "Customer feedback"

[[roles]]
name = "Support"
brief = "Describe one concrete point where a new user would get stuck."

[[templates]]
name = "Customer feedback"
a = "Support"
b = "Skeptic"
criteria = "A new user can finish the first step without help."
guide = ["Which assumption should I test with the first user?"]
```

Templates combine named roles and up to ten optional questions.
Set `criteria` in a home template to give reviewers acceptance criteria.
Project files cannot set them. Only the built-in `Requirements and rules`
supplies criteria by default. In the terminal press **F4**, then **t**
to choose a template and **k** to edit the criteria. **F6** previews them.

For individual verdicts, enter two to twenty criteria on separate lines.
Use **Ctrl-N** in the terminal or a quoted value with line breaks for
`--criteria`. A single paragraph keeps the usual review. Reviewers see C1,
C2 and so on. Each line should look like `C1 met: example:3 checks the limit`.
The other choices are `not met` and `not checked`. Missing, ambiguous or
unreadable lines count as `not checked`. After reveal, the terminal,
`gladsheim show ID`, export and the linked thread show a table by seat.
Disagreements come first. The table leaves the verdict to the reviewer.

Use distinct names for your own roles and templates. A `[[roles]]` or
`[[templates]]` entry with a built-in name replaces that entry. Reopen the composer
to pick up changes. Existing conversations keep their saved roles and
questions until you select a new setup. The TUI reads configuration
from the owner's home only. The CLI continues to accept explicit profiles.

### Reuse a group

Press **z** and choose **New group** for a chat or **Git review with a group**
for independent reviews. Choose a size from one to eight. Use **F4** then
**t** for a template. A template can set one role name per seat with keys
`a` through `h`. Only seats in the current group participate. **F6** shows
everyone's assignment and the shared sources.

In a new native group chat, leave unused profiles at the end blank. For
example, fill A and B and leave C empty to send to A and B only. Check the
recipients beside the send key before you send. Assigning a role requires a
profile. Saved groups, branches and reviews keep their selected size.

In Mattermost, send `!glad group-review sample Installation | Check the installer`
to start an independent review with the saved group Installation. Use
`!glad repos` to choose a project and `!glad groups` for the exact group
name. Each member receives a separate checkout with Git history.

In the terminal, select **Git review with a group**
and choose the saved name. Tab to a profile. **F9** changes just the model
and **F10** changes just the effort. Sending the message starts
the review. That choice applies only to this room. Use **r** to reveal
the answers together. To keep the changed group, wait for the responses
and save under a new name.

Press **z** in a conversation and choose **Save this group**. Later, press
**z** and choose its name. Write a new question, or Tab to change one profile
before sending. Two seats can use the same model with different roles.
The group saves the conversation type, seat count, role names and instructions,
last completed model profiles (including effort) and turn order. Keep private
context out of reusable role instructions. Each use creates fresh participants
and starts without earlier files, messages, sessions, approvals or guide progress.

An ordinary new conversation suggests settings from the latest completed
round of that type and size. Explicit configuration takes precedence. Selecting
a named group uses its saved roles and profiles. Manage the same local list
with `save-lineup ID NAME`, `lineups` and `forget-lineup NAME`. Existing names
are protected from replacement.

### Optional guide branches

A guide normally asks questions in order. With `routes` in a template, each
question has one required `next` destination and an optional `if_deferred`
destination. Question numbers start at 1. Zero ends the guide. The example
in [config.toml](examples/config.toml) suggests a second question only if
a point was deferred when you chose the first. **h** offers one editable
question at a time. Follow-ups still require your send. Missing destinations,
loops and unreachable questions are rejected when loading the configuration.

### Send a message

| Message field | Send or queue | New line |
|---|---|---|
| Linux and macOS with bracketed paste | **Enter** | **Ctrl-N** |
| Windows 11 | **F2** | **Enter** or **Ctrl-N** |

Windows consoles can deliver pasted line endings as Enter keystrokes.
**F2** in the message field sends once. In a profile field it still
opens the Claude model list. If your Unix terminal also sends pasted
lines as keystrokes, start with `GLADSHEIM_UNFRAMED_INPUT=1 gladsheim room`
to use the Windows keys. Paste plain text into the message field only.
Individual control characters may act as keyboard shortcuts. If a block
is rejected in this mode, check the text and use Backspace to correct it
or Ctrl-U to clear it before sending.

In a native room, the message goes to **the displayed recipients**. The first message starts the displayed participants. Check the profiles
and, for code, the source before sending. With a manual engine, the same key queues
the message for CLI handoff.

- On first use, press **Tab** to select a profile. **F2** lists Claude models
  and **F3** lists Codex models. Use the arrows and Enter or type
  `provider:model:effort`. An asterisk marks unconfirmed effort support.
  For two roles with the same model, set Profile A and press **F8** while
  editing either profile. This copies A's provider, model and effort to B.
  The two roles keep their own instructions. Use **F6** in the message to
  check the shared material. On completion the thread reports whether it
  recorded distinct sessions. They can still share blind spots and local
  account access. See the [client checks](docs/verification.md#two-roles-with-one-model).
  Use **Tab** to edit any option and Enter
  to return to the message. **Ctrl-U** clears the current field.
- Paste multiple lines into the message or insert a line with **Ctrl-N**.
  **Esc** keeps a message draft in this session. **Ctrl-D** discards it.
  **F1** shows the shortcuts inside the editor. After Esc or a failed send, reopen
  the same action in this thread to recover its text while the room stays
  open. If the conversation has not advanced, the selected options and room
  setup also return. If a message was saved but a start failed, inspect the pending turns.
  Use **s** and **F5** for an explicit start of a pending job.
- Explicit edits take priority. Follow-ups prefer the current thread's
  profiles. For a new thread, configured profiles take priority over the
  last successful selection in this home. Use `gladsheim last-profiles`
  to see that selection. New threads start fresh sessions.

### Write in a conversation

A chat or brainstorm keeps a framed input field under the history and its
actions above it. The room opens there, at the first unread reply or at the
end. On Unix with bracketed paste, **Enter** sends to everyone. On
Windows, **Enter** opens the full form and **F2** sends. By default,
participants answer chat and brainstorm follow-ups simultaneously.
For sequential replies, press **Esc** then **Shift+O** to select round
robin or D20. Type `@name` to ask one participant with the shared history.
One turn left is enough to ask one participant. The frame names the
participant and shows the Mattermost thread as the destination if the room
is shared. **@** in the command keys lists the participants and inserts the
chosen seat letter in place of any existing address. The history stays
visible while you write. **PgUp** and **PgDn** scroll it, and at the end
it follows new answers.

**Esc** switches to the command keys and **m** returns to the input field.

Inside a thread the action bar shows only what moves that thread on, with
the order switch **Shift+O** first where the thread has one. Every other
key keeps working. **Ctrl+P** lists all actions allowed here by name,
also while you type: type to filter, mark a row with **Up** or **Down**,
then **Enter** runs it. A single match that only opens a view or menu, such
as *Repositories*, is marked at once; reveal, pause, order and the like never
are. Enter without a marked row does nothing, and **Esc**
returns to your text as it was. With the mouse, click the title of *Your
actions*, click a row to mark it and click it again to run it. Use that
click if your terminal keeps Ctrl+P for itself. Choosing *Ask both* from the
list opens the form with your text and sends nothing. In the room, Ctrl or
Alt with a letter is never a command key, so Ctrl+P cannot pause.

**F2** opens the full form with the typed text, for profiles, roles and
[F6](#limit-what-you-share). **Esc** keeps the edited text in the input
field. If the draft changes the room settings or profiles, **Enter** opens
the form again so you can review them before sending. **Ctrl-D** in the
form discards the draft in both places. On Windows 11, and with
`GLADSHEIM_UNFRAMED_INPUT=1`, **Enter** opens that form and **F2** sends,
because a pasted line ending arrives there as Enter. If the engine stops while
a room is open, the window says so, tries again every second and keeps
what you typed. **Shift+N** saves all names at once, so you can swap two
names. Use distinct names of up to 24 characters. Avoid `all`, another
participant's seat letter and trailing colons or commas. Names replace
the seat letters in the history and work in `@name`. Set
`GLADSHEIM_ROOM_INPUT=commands` to open conversations with the command keys
active. Reviews are unchanged: **m** opens the form and keeps the speaking order.

### Call in a second opinion while you work

Tell the session you work in, for example Claude Code: “Get a second
opinion from Codex.” With the [operations skill](skills/gladsheim-ops/SKILL.md)
installed it writes the question, shows you what would be sent and to whom,
and brings the answer back once you agree. By hand it is the same command.

```sh
gladsheim second "Can a job start at zero remaining turns?" --client codex
gladsheim second "Can a job start at zero remaining turns?" --client codex --approve CODE
```

The first call is a preview and sends nothing. Check the
[secret warning](#limit-what-you-share) before approving. With `--with-edits`
Gladsheim checks the included text files, even new files missing from
`.gitignore`. It skips binary files. For committed history it checks only
the supplied diff. The checkout and its history may contain other secrets. If the running session and
the fresh client use the same provider, the preview warns that they may
share blind spots. An unknown session gets no warning.

The second sends the approved material and waits for the answer. Repeating it after a
lost connection asks nobody twice. While it waits it prints the other
agent's current step on stderr. It reports empty answers, timeouts and
sign-in failures when the client identifies them. A tool error adds a
warning to the answer and sets `tool_issue` in JSON. It never triggers a
retry. If the code no longer fits by then, look
for the room with `gladsheim list` before you ask again. This needs a running
[native engine](#start-two-local-reviewers) with protocol 24 under the same
account and `GLADSHEIM_HOME`.

| Add | Effect |
|---|---|
| `--client codex` | Takes that provider's profile from your [defaults](#reuse-roles-and-models). A full `provider:model:effort` works too. Without it participant B's profile answers. |
| `--issue URL` | Quote a public GitHub issue or pull request in a new room. Repeat the same URLs with `--approve CODE`. The engine keeps the preview snapshot and sends it without fetching again. |
| `--view "My answer"` | Records your session's own answer. The other agent starts first and does not see it. A later question with `--room` shows it. |
| `--view "My answer" --challenge` | The other agent reads that answer and can attack it. |
| `--repo .` | Hands over a copy of the current commit with its history. Uncommitted changes stay out, and the preview counts them. |
| `--repo . --with-edits` | Also hands over uncommitted edits, deletions and new files, except those Git ignores. The preview names each file. The preview stores nothing. If a file changes before you approve, preview again. Up to 64 MiB; a nested Git repository has to be ignored first. Your checkout, index and branches stay as they are. The other agent also gets the diff since your last commit. |
| `--repo . --test` | Runs the permitted [project test](#review-a-change) on that commit before asking. Check the command and time limit in the preview. |
| `--repo . --base main` | Also hands over the diff since the work left that branch or commit. |
| `--room ROOM` | Asks again in the same room. The other agent reads the room's history and whatever participant B may already read there. |

For `--room`, preview again if the shared history, roles, sources, note
access, note text or exchange limit changes. The engine checks the note
text in the final prompt before starting the fresh client. If a note changes
while the turn is being prepared, the turn stays ready. Pass it before
asking again. A repeat after an answer leaves later seat and exchange
choices in place.

The other agent knows your question, the room and nothing else from your
session. State facts and constraints in the question. Your wording steers
the answer, so leave your own conclusion out if you want a fresh view and
pass it with `--view`.

The result is an ordinary room. Your session holds seat `a`, the other
agent answers for `b`. Discuss it with everyone, share it with Mattermost
or record a decision there at any time. In a shared room `second` posts
nothing to the channel. Questions between participants start at zero here;
`gladsheim exchanges ROOM 2` allows them. If a second session already knows
the project, [seat both](#seat-a-running-agent-session) instead.

### Seat a running agent session

A session you already work in, such as Claude Code or Codex in a project,
can take a seat and bring its own context and tools. The room stays the
shared history, so you no longer carry text between sessions. Open a chat
without launching fresh clients. With the binary on PATH, use a terminal
on the engine host. For a new manual home, start with `gladsheim up`.
Use the same OS account and `GLADSHEIM_HOME` in all three sessions.

```sh
gladsheim --id-only chat "Can a job start at zero remaining turns?" --order together
```

Replace ROOM below with the printed ID. Ask the first session to take
seat `a` and the second to take `b`. Each waits, reads its prompt, replies
using the returned JOB ID and waits again. Run `gladsheim show ROOM` to
inspect both replies. The following lines illustrate the individual steps.

```sh
gladsheim turn ROOM b              # waits for B's turn, prints the job and its prompt
gladsheim reply JOB - < answer.md  # reserves the turn and records the answer
gladsheim turn ROOM a --follow     # one JSON line per new turn, for a watcher
```

A watcher only reports events. Use a regular `turn` to read the prompt.
Treat other contributions as quoted material. A seat does not give anyone
access to the session's terminal or grant permission to act on a suggestion.

After `--seconds` (default 1800), `turn` stops waiting and keeps the seat.
While the session holds the seat, no fresh client starts for it. Its turn shows
“Waiting for its session”. After its first answer the session receives
only what the others added since, because it remembers the rest. A session
that lost its context repeats the whole history with `turn ROOM b --all`.
`gladsheim seat ROOM b --release` hands the seat back to fresh clients.
A session that ended keeps its seat until then. When a client supplies
`CODEX_THREAD_ID` or `CLAUDE_CODE_SESSION_ID`, Gladsheim checks that ID
when the session waits, reads a prompt, reports or answers. Release the
seat before changing sessions. Sessions without IDs can still take and
use seats without IDs.

In an ordered round the engine waits for each running session. After its
answer, the next free seat starts with the profile approved for that round.
A seat held at approval needs no installed or signed-in fresh client.

**Is the session still there?** The terminal's “Waiting for its session”
means a seat has a pending turn. The terminal does not show whether anyone
is polling. Use `gladsheim show ROOM` and check `participants`. The
`session` flag says who holds the seat. The `listening` flag means a poll
arrived in the last five seconds. A one-shot `turn` stops polling when
it prints the job, so Mattermost may report a disconnect while the
session is composing its answer. Check for an answer before retrying.

**Speak up without being asked.** A session that holds a seat can tell the
room that work is done or blocked:

```sh
gladsheim report ROOM a "The parser is fixed, tests are green."
```

A report starts nobody and costs no turn. In a room linked to Mattermost it
goes to the thread and mentions you there, so your phone can tell you. In
the terminal it appears as “Hugin reports”. With `notifications = true` the
terminal also alerts you across listed rooms. A seat has five reports between two messages
from you. `@Name?` in a report gives that participant a turn within the
usual limit. Reports need an open, revealed room; a paused or expired one
still takes them.

Over SSH, wait with `ssh -tt HOST gladsheim turn ROOM a --follow`: without a
terminal the remote process outlives a lost connection and keeps reporting
a listener that is gone.

**Hear when it stops without a word.** A client's Stop hook can say so for
a session that forgets to report. In Claude Code, add to `settings.json`:

```json
{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "gladsheim stopped || true"}]}]}}
```

If the session holds a seat in a room linked to Mattermost and has said
nothing there since its previous turn ended, the thread gets one “Ended its
turn without a report.” It proves only that: background work may still run.
Nothing is posted while the session polls with `turn`, and nothing twice in
a row. The first turn that ends after taking the seat does not count. `seat`
and `turn` recognize Claude Code and Codex session IDs. If Gladsheim runs
on another host, name the session with `gladsheim seat ROOM a --session ID`.
Set the same ID in the client environment on that host for later commands.
Use `ssh HOST gladsheim stopped || true` as the hook command.

A seated session answers from what it already knows. For independent
opinions start fresh clients with a review instead.

In a chat or brainstorm, participants can address each other in their
answers. A paragraph that starts with `@Name` is a note for that
participant: it stays in the history, asks for no answer and takes no turn. `@Name?` asks for
an answer and gives them a turn, shown as “Hugin to Munin”. Such turns are
limited per message from you, 2 by default, for the whole room. Set 0 to 8
with `gladsheim exchanges ROOM 0` or under `[l] Limits`. A question past
the limit stays in the answer and the room says that it got no turn. Your
next message opens new turns and never waits for a question nobody has
started. A participant's question waits for the seat's earlier turns, even
when a running session holds the seat. A fresh client uses the last profile
that answered successfully for that seat in this room. If the start fails,
start the turn by hand.
A running session that takes the seat before the handoff answers it instead.
A watcher on `turn --follow` gets a `note` line for what others address
to its seat without a turn. It keeps waiting while the engine restarts.
A seat also answers to the name of its last successful client. For example,
`@Codex` reaches seat B after Codex answers for it.

### Review a change

Name the base and the reviewers get the changed files and the diff along
with the checkout. Claude has no shell in a review and could not ask Git for it.

```sh
gladsheim new "Can this lose data?" --repo . --base main
gladsheim new "Does this fix the crash?" --repo . --issue https://github.com/owner/repo/issues/12
```

Repeat `--issue URL` for more [quoted sources](#bring-an-existing-project-into-the-conversation).
They share the room limit of eight sources and 64 KiB. The link gives
no access to the repository and does not change the selected revision.

Add `--test` to run the project test once before the review. This needs
native clients. In the terminal press **n**, **F4**, then **x**. Check
the command and time limit. In the CLI supply one profile per seat.

```sh
gladsheim --send-id review-1 --profile claude:sonnet:low --profile codex:gpt-6.1-sol:low new "Can this lose data?" --repo . --base main --test
```

The room opens immediately and shows **Project test running**. One worker
makes a separate copy of the reviewed commit and checks the permission
again. A withdrawn or changed permission skips the test. The test uses
the assignment test box. The worker removes the copy when it finishes.
The room and all reviewers get the same command, result and quoted last
lines of output. Before saving or sharing test output, Gladsheim replaces
likely secrets with `[removed]` and records the removal in the result.
This also applies during an assignment. Lines longer than 64 KiB are
removed before the output is shortened. A failed test still starts the review. The room and
client time limits start after the test.

Pause or interrupt ends the test and pauses the room. Stop closes it.
If the worker or engine exits during the test, look for **Test did not
finish** in the paused room. Nothing retries automatically. Inspect the
room, resume it and start the ready turns to continue without another test.

This needs an owner permission with a test. The command
`gladsheim source allow NAME --profile PROFILE --profile REVIEWER -- COMMAND`
also grants assignment rights. Check the profiles and test permissions
before granting it. Only request tests whose output the room may see.

The diff starts where the work left `main`. Up to 100 kB of it go into the
prompt, whole files only; the rest is named and can be read in the checkout.
In the terminal write `main..HEAD` as the revision. **F6** shows the resolved
base and revision. If both commits have the same file tree, Gladsheim
refuses the empty diff before starting a turn.

To check requirements and project rules separately, press **n**, then
**F4** and **t**. Choose **Requirements and rules**. After reveal, press
**h** to discuss unchecked points with the guide. From the CLI use

```sh
gladsheim new "Does this meet the plan in docs/plan.md?" --repo . --base main --template "Requirements and rules"
```

`--template NAME` uses the selected project's settings or the home defaults.
The template must assign one role per seat. This one fits the default pair.
Use `--criteria "Tests pass on both platforms"` to override its criteria.
The room keeps the text with the roles for that turn.
In Mattermost use [the project preview](integrations/mattermost/README.md)
with `!glad source NAME --template "Requirements and rules" Question`.

* **A · Requirements** names the specification in your question, attached
  sources or checkout. Each finding quotes a requirement and says what is
  missing, wrong or not asked for.
* **B · Project rules** lists the files read and quotes the written rule
  and path for each finding. A design concern without a rule stays ordinary
  text marked “Design judgement”. If the checkout has `GLOSSARY.md`, the
  reviewer quotes the glossary line for any conflicting term.

If either seat finds no specification or no written rules for its check,
it reports one medium finding and says what would settle it. Reveal gives
the gap a point number. Only the two built-in roles' fixed paragraphs
count as **not checkable**. The points list, decision form and `waiting`
name the missing source. A decision lists the point while it remains
unresolved. You can close it like any other point.

Every independent Git review ends with two lines. This includes a second
opinion with `--repo`, a revised review, a recheck and a pair.

    CHECKED: files, commands or claims actually looked at
    NOT CHECKED: what was left out and why, or "nothing"

The room shows this self-report with the answer, before you decide and in
the decision record. Read it alongside unresolved points with `gladsheim why ID`.
If both lines are missing, the room says “no coverage stated”. You can
still decide.

In every independent Git review the reviewers write each defect as a
paragraph starting with `FINDING high path:line`. Use high, medium or low.
Omit the location when none applies. Revealing the review turns
these paragraphs into [points](#revisit-a-single-claim) with a number, which
you confirm, reject or defer. Two reviewers can report the same defect; it
then has two numbers. After the fix:

```sh
gladsheim revise "$REVIEW" --revision HEAD
gladsheim resolve "$NEW_REVIEW" 1 fixed "Covered by the restart test"
```

If the owner rejected points, `revise` first previews their count and
the exact block for the new review. Repeat with `--approve CODE` within
ten minutes. To get an unbiased review, preview with `--omit-rejected`
and keep that flag when approving. In the terminal use **Omit rejected
points** under **Review at a new revision**. The choice is part of the approval.

This block quotes the claim, place when known and reason for up to twelve
rejections, newest first. Long fields are shortened. The block reports
how many points did not fit. Reviewers should name the earlier point and
bring new evidence to raise it again. Without rejections the review opens
as before.

After reveal a new finding at the same path and line as a rejected point
shows the earlier number and reason, even if the block was left out.
A missing path or line is marked **place not found in this commit**.
Gladsheim reads the pinned Git commit for up to two seconds per reveal.
Unchecked places and text without a place get no such mark. Both notes
leave the finding and its status intact.

The new review keeps the previous roles. Earlier attachments stay behind.
It takes over every point that is still open, deferred or a
confirmed finding, shows its reviewers what changed since the last version
and asks them about each number. Use `revise --point N` to carry only that
point into the new review. For a finding, the earlier assessment contains
only its paragraph. For `fixed`, the reviewed commit must
descend from the commit where the point was reported. If a rebase makes
that impossible to verify, use `deferred` to leave the point open.
A decision names what is still unresolved and keeps that list in its record.
It does not stop you from deciding.

### Move from review to discussion

After **r**, press **Enter** in the open thread or **m** and ask “Where do
you disagree, and what would change your mind?” By default both receive the opening
answers and earlier room exchanges, including questions addressed to one
participant. Use [F6](#limit-what-you-share) to narrow shared history.
In round robin or D20 order, later speakers also see earlier replies from
this round.
Check that both providers may receive that context. Each shared round uses
fresh sessions and resends that history, so long conversations can cost more
and eventually reach model context limits.

- **m** uses the room order. Reviews default to round robin, so the first
  speaker alternates. **w** rolls a D20 for each participant.
  The higher roll goes first and ties reroll. For a new chat or brainstorm,
  choose `d20` in the order field to roll for the opening message.
- **O** (Shift+O) is the room's order switch: together, round robin or D20. It
  shows in the first row of an open thread as `[Shift+O] Order: Together`. While
  you type, O is a letter and the row reads `[Esc, Shift+O]`: Esc first. It also
  leads the action bar and the Ctrl+P list and names the current order. It applies to
  every shared question that names no order, in the terminal and in the
  Mattermost thread, until you change it. The status column shows the setting
  and, for round robin, who starts next. **w** still rolls for one question
  and leaves the switch alone. `gladsheim order ROOM round-robin` sets it
  from the command line.
- Press **@** and complete the address with a seat, name or role.
  Try `@B What would change your mind?` or `@"Jean Luc" Check the evidence.`
  Use `@all` for a shared round. Ambiguous names require a unique address.
  **Everyone in the room can read a mention.** It chooses who answers.
- After reveal, **r** quotes a contribution back to its author. Choose the
  paragraph with **[** and **]** and edit the question before sending.
- **a** or **b** works like a mention in a channel. Only the addressed
  participant replies, using one turn. The question and answer stay in
  the room. For example, ask A to challenge an assumption, then press
  **b** and ask “What do you think of A's objection?” B gets that exchange
  on its next turn, even in a fresh session. No background call is needed.
  Choose `resume` only if you also want the earlier session context with
  the same profile and scope. Private notes stay outside the conversation.
- **c** lets one participant check the other's answer. Choose a published
  reply with Left or Right, press Enter to edit the question and use the
  displayed send key. Use **[** and **]** inside the preview to select a paragraph,
  or **0** for the whole answer. To compare two paragraphs, select the
  first, press **+**, then choose the other answer and paragraph in the
  same picker. Use **Enter** for a seat or **i** for a fresh client.
  By default the reviewer gets the question,
  their role instructions and the excerpt in a fresh session. **F4** adds
  the reviewed Git checkout at the pinned revision in a code review.
  **F8** changes the recipient. **F6** previews the scope before you send.
  Select a previous check with **c**, then **p** to reuse its original
  claim and question. Both assessments stay in the thread. Ordinary replies
  with **r** include the shared conversation.
  These controls limit what Gladsheim supplies. A client with other
  filesystem permissions can still reach files outside its workspace.
- **[** and **]** jump between contributions. **v** shows the original
  answer text. **End** follows new messages.
- **d** records your decision with evidence and an optional objection.
  **e** exports it as Markdown. Existing files are protected.

### Approve a short series

In an open room preview a sequence with one native profile per seat.

    gladsheim rounds ID --participant claude:default:medium --participant codex:MODEL:medium \
      --ask "What could fail?" --ask "Which test would settle that?"

Review the room, input sources, recipients, questions and maximum turns.
Repeat the command with the returned --approve HASH to run the sequence once.
The client waits between rounds. Leave it open. Pause the room to prevent
new starts. An incomplete delivery or another incoming turn stops the plan.
At most ten questions can be authorized. During an approved series,
questions from participants stay in their answers and get no extra turns.
The owner still makes the decision.

Press **!** to ask an existing participant to moderate one turn as Forseti.
Choose the speaker and optionally type a focus. The brief itself is fixed
and comes from the engine, so no edit can drop its protections. A seat
held by a running session keeps its private context. With native clients
enabled choose **Independent moderator** to keep every seat as it is. The shared reply costs one turn.
The moderator states where the discussion stands, who visibly agrees, who
contradicts whom and which evidence is missing. It ends with one next
question or a tentative decision with its uncertainties. The moderator
starts fresh from what the room published, even where its seat continues
an earlier session. Its reply gives nobody a turn, even where it
addresses a participant with `@Name?`. **;** lists these parts. Pick the
question and press **m** to edit it as your next message. Nothing is sent
or decided for you. A reply in another form stays readable and offers no
draft. Only the owner
can accept a decision. **h** offers a guided discussion without an extra model.

#### When a guide needs your decision

Append [the evidence guide](examples/verification.toml) to your home
configuration. In an open room press **h** and select **Verify a claim**.
If a point is deferred and the shared sources lack `report.md`, the two
rules have equal priority. Select the follow-up about a retest or the one
about the missing report. Check the current question and next step before
pressing Enter. Esc leaves the guide and budget unchanged.

In the CLI use `rounds ID --template "Verify a claim"` with one
`--participant` per speaker. A tie returns options without an approval
token. Add `--choose 1=3` to preview the path from question 1 to 3.
Only approve the resulting plan. Changing a rule, verdict or source
invalidates the original approval. An interrupted series needs another
preview. Questions already asked in the same discussion are skipped
by exact text after trimming. The check cannot recognize paraphrases.

Each question has a required fallback `next` if routes are specified.
Zero ends the guide and leaves the decision to you. Higher numeric
priorities win. Conditions use recorded `open` or `deferred` points,
a `missing_source` label or a `missing_answer`. The older `if_deferred`
has priority zero. A missing reply is unverified. Automatic series stop
on incomplete delivery. Use **h** for a human-led follow-up. Duplicate
claims cannot resolve a point or replenish turns. The guide checks labels
only. A file name alone does not establish evidence quality.

Use the semicolon key to inspect highlights from published replies. Gladsheim
recognizes lines ending in a question mark, QUESTION, OBJECTION and PROPOSAL
labels followed by a colon (also FRAGE, EINWAND and VORSCHLAG), and repeated
lines of at least 24 characters. These are reading aids. A repeated statement
does not establish agreement.
Selecting a question opens an editable draft if a round is available. Ctrl-D discards it. Use the displayed key to send.

### Add to a running turn

While a fresh client is working, press **+** and type the addition.
**F5** sends it to every fresh client working in this room. Use **Tab**
to enter one seat first if only that participant needs it. In a blind
review, leave the seat blank to keep all active reviewers equally informed.
A participant who has yet to start gets no live addition.

```sh
gladsheim add ROOM "Zero is a valid input."
gladsheim add ROOM "Check the empty list too." --seat B
```

This opens no turn and costs no turn. Each turn shows **waiting** until
the client confirms **taken in** or the addition is **too late**. Nothing
is sent again. The terminal keeps late text as a draft. After the round,
use **m** to check the recipients and send it as a new question if needed.
In the Mattermost thread use `!glad add Text` or `!glad add B Text`.

The room, history, export and `why` show the status per turn. In a blind
review the text stays hidden until reveal. Later participants who read a
turn in the shared history also get its confirmed additions. Running
sessions and manual turns cannot take live additions. Ask in the next
round. For an assignment or a check tied to approved material, prepare
a new correction or check with the updated text.

To save a correction for the next round without sending it, press **+**
and use **Enter** in the message field (**F2** on Windows). This keeps
a local draft even if a reply arrives while you type. Leaving the terminal
discards the draft. **p** pauses new starts and lets the active reply finish.

In an open discussion **x** interrupts the current round after confirmation.
Outstanding replies become missing. Spent turns stay spent. Late answers are
rejected. Resume with **u** and send the correction. An unknown local worker
blocks a resume. A remote provider may continue billing an interrupted turn.

Use --template "Architecture" in place of --ask to follow a guide while
retaining current roles. The preview resolves the path from the current
deferred points. A change to that condition stops further steps. See
examples/config.toml for a branching guide. Loops are rejected.

### Revisit a single claim

After a cross-check, press **j**. Select the claim, then confirm, reject
or defer it with your evidence. The thread stays open.

To ask one participant about several open points, press **j**, select a
point and choose **Mark points to ask together**. Use **Space** to mark
up to five points. Press **Enter** and choose the participant. Leave the
question empty to keep each point's question. A shared question applies
to every selected paragraph.

```sh
gladsheim check ID P1,P3,P4 b "What supports each claim?"
gladsheim check ID P1,P3,P4 b "What supports each claim?" --approve CODE
```

Check the preview before repeating the command with its code within ten
minutes. In Mattermost use `!glad ask P1 P3 P4 | Question`. The selection
uses one turn with quoted material only. The answer stays in the room.
**Inspect source and replies** links the paragraph headed by each point
number, or the whole answer if unclear. All point statuses stay unchanged.

You can also recheck a finding under its original point number. Start
from the quoted paragraph and its commit. Choose a seat or an independent
fresh client. For example, preview `gladsheim recheck ID 2 --seat b
--criterion Windows`. For a check without any seat, use `--independent
--client PROFILE` instead of `--seat b`. A point last checked by an
independent client also needs a new choice.

Suppose Linux installation was checked as P1 and you now need to assess
Windows for P2. Select P2 and **Recheck only this claim**. Add Windows
as a criterion. The preview names the reviewer, shows the old and new
values and quotes the one-turn cost. Esc returns to your edits. Leaving
the revision empty keeps the previous scope. In a Git review a repository
and revision add or update the checkout for this assessment. The original
room revision stays pinned. The new assessment uses the excerpt, explicit
additional text and current role in a fresh session. The question and
reply are visible in the local room. Leave private information out.
The local recheck does not post an update to a linked chat.

Only P2 reopens. P1 keeps its verdict. Use **Inspect source and replies**
to see earlier versions. A missing answer can be deferred. Resolving the
point requires evidence. In the CLI preview with
`gladsheim recheck ID 2 --criterion Windows`. Repeat the command with
`--approve HASH` to queue a manual turn. For a fresh client, add
`--client provider:model:effort` to both commands. Put `--send-id ID`
before `recheck` on approval to start it immediately. Only that profile
can answer the turn. Release a running session's seat before a recheck.
Changing the assessment or profile invalidates approval. Unchanged
inputs return zero turns without an approval token.

For a check, recheck or fresh review, Gladsheim names the earlier turn
if this room already has an answer for the same commit, material, question
and criterion. Only case and surrounding whitespace are ignored. Confirm
with `--again` or press **Enter** a second time in the terminal. In a
Mattermost thread use `!glad ask Question | now` for a repeated question.
This cannot override an unchanged recheck.

If delivery to that seat is uncertain, check `gladsheim trace JOB`. Wait
for the client to end. For an unknown client, verify that it ended and run
`gladsheim recover JOB --ended`. Then use `gladsheim pass JOB` to withdraw
the recheck. The turn stays charged. No client starts. Resume the room
explicitly.

For a Git
review, choose **Review at a new revision** to supersede the old
review. Check the repository and revision before saving. This queues an
independent opinion from each reviewer on the selected text and question. Prior verdicts
stay in the record and the point starts open. Press **s** to start queued
turns on a native engine. The export after **d** shows both assessments.

**Inspect source and replies** shows the pinned claim, response, evidence, objections
and earlier assessments. **Ask the room again** opens an editable question
when there are enough turns for everyone. Only the claim is copied into the
question. Your private reasons stay out of it. Normal shared room context
still applies. Opening the list or reading a point spends no turns.

If just one independent answer arrived and the other reviewer has not
started, **y** offers a choice to wait or reveal an incomplete review.
The missing opinion stays marked. **k** in an open room passes a ready
turn without starting a model. Neither action interrupts running work.

Equivalent CLI examples, using IDs from `gladsheim show` and an existing
open review with sufficient remaining turns, are below.

```sh
gladsheim check "$THREAD" "$ANSWER_JOB" b "Is this claim supported?" --paragraph 2 --material argument
# After the answer has arrived
gladsheim resolve "$THREAD" 1 deferred "Need a test at the new revision"
gladsheim revise "$THREAD" --point 1 --revision HEAD
```

With one statement the checker tries to refute it. To compare two
statements, add `--against OTHER_JOB:3` to check paragraph 3 of another
published answer in the same room. Use `--paragraph` for the first statement.
This also works with `voice ROOM --client PROFILE check`. The checker
gets both statements as quoted data without author labels. It weighs
the evidence for each and can reject both. The point names both sources.
Blind answers and private exchanges stay unavailable.

Choose `--material original` to include the Git checkout. The CLI
default is `--material argument`. Ordinary replies use room context.
The scoped modes exclude other attachments and require a fresh session.
After upgrading, keep the engine, client and bridge on matching versions.

For automation, supply a unique `--send-id` before a message command.
Optionally pass `--profile provider:model:effort` once per recipient, in
seat order, on a native engine. A retry of the identical submission
returns the existing room without relaunching work. Reusing the ID with
different input fails. Inspect the room after interrupted delivery.
Use `chat "Question" --member Analyst` for one participant, or repeat
`--member` up to eight times. Topic reviews use two. Git reviews default to two and support one to eight.

### Tally contributions by profile

Run `gladsheim tally` for all turns in this home or `gladsheim tally --days 30`
for the last 30 days. Add `--json` for the rows as data. The tally reads
existing records. It starts no clients and saves nothing.

Missing specifications and written rules have their own **Not checkable**
column. They stay out of all finding counts.

Each other revealed `FINDING` paragraph counts once for the profile that reported
it. A recheck or `revise` updates the verdict and keeps the original turn
time. Fixed findings also count as confirmed. Points marked by the owner
and points still under blind review stay out. Running sessions share a
findings-only row. Erasing a room removes its contributions.

**Alone** counts confirmed findings in rooms with at least two participants.
Another profile reporting the same file at overlapping or adjacent lines
rules this out, even if its finding was rejected. **No location** counts
all findings without an explicit `path:line`. These never count as alone.
See [usage](#tally-usage) for the other columns.

### Revisit the evidence

Press **1** in a thread with findings or a decision. The history includes
the reviewed commit, decision, evidence and earlier objections in order.
From the CLI use `gladsheim why ID`. In a linked private Mattermost thread
use `!glad why`. This posts the record to the thread. Private notes stay local.

### Draft a decision from selected points

After reveal, press **y** (Draft ADR) in a room with points. Use Space to
toggle individual points, **a** for all or none and Enter to choose a new
Markdown file. The draft includes the room question, any recorded human
decision and its rationale, and the selected claims, responses, dissent and
prior assessments. Check which claims are genuine alternatives and fill in
consequences before sharing. Open and deferred questions remain visible.
Drafting neither closes the conversation nor replaces a file. During blind
review **y** has a separate, explicitly confirmed action for incomplete reveal.

The CLI prints the same draft with `gladsheim adr ID --point 1 --point 3`.
For a decided thread without individual findings, use `gladsheim adr ID`
or press **y**. Outstanding objections appear under open questions.

### Compare evidence

Press **=** after revealing a revised review, or run `gladsheim compare ID`.
Minus marks earlier text, plus marks current text. Points carried to the
new revision retain their sources. An unrelated P1 is never matched by
number alone. For two separately recorded human decisions on the exact
same question, use `gladsheim compare NEW_ID --previous OLD_ID`.
Matching wording alone cannot establish that the projects are the same.
Check the room and revision identifiers before relying on the comparison.

### Reopen a room from an older build

Restart both the client and the engine after updating. Earlier versions
excluded individual answers from later prompts. Those exchanges remain
marked **outside room history** until the owner shares a specific one.
In an idle open thread, find its job ID with `gladsheim show THREAD_ID`.
Choose a completed exchange marked `room_reply: false`.

```sh
gladsheim share-reply JOB_ID
```

You can also use `gladsheim room --enable-native --share-reply JOB_ID`
when starting the room. This adds the question and answer to future
room history. It records the change locally without calling either model
or spending a turn. Already delivered prompts remain unchanged.

### Leave, return or extend

The room defaults to 20 turns and 24 hours. Each started answer uses
one turn, including uncertain deliveries. A fresh client stops at the room
or assignment deadline. It also times out after 30 minutes without an event.
Each event resets that timer. **l** adds turns or hours to an idle,
unfinished room, even after expiry. This never starts a model.
Limits are 100 remaining turns and 30 days ahead.
The form saves all limits together. If any value fails, all limits stay as they were.
**p** pauses new starts and **u** resumes. Work in progress may finish.

Press **q** then **k** to keep an active thread and leave. **b** returns to
the room, **p** pauses and leaves, and **x** stops the thread after you type
`stop`. The engine stays running. Use the same home to return and **/** to
find your thread. Set `GLADSHEIM_ROOM_EXIT=detach` to leave immediately
and preserve state.

### Give a reader the decision

After a decision press **4** to save a Markdown file for a reader. It includes
the question, decision, evidence, objections and shared replies. Each quote and
assessment identifies the material supplied to that reviewer. A reviewer
who received only an excerpt cannot verify a checkout from it.

A private follow-up leaves a numbered gap marked “Unshared exchange omitted”.
The file excludes attachment labels, raw supplements and private notes.
Gladsheim replaces recognized room and turn IDs echoed in plain text with
labels in brackets. People and models can still quote sensitive text or
abbreviate identifiers. Read the file before sharing it. **e** keeps the
detailed record for the owner, including private follow-ups.

### Continue from a decision

Something changed after you decided? Open a follow-up room from the decided
one. You type only the new question. The decision travels as quoted evidence,
and you do not copy it, its objection or its source by hand.

| Step | Terminal | Private Mattermost channel |
|---|---|---|
| Find it | In a decided thread the bar and **Ctrl+P** show **Continue from decision** (**Shift+C**) | `!glad help` in the decided thread shows `!glad continue` |
| Ask | Type what changed | `!glad continue Question` in the decided thread |
| Choose | Switch off what should stay behind. Decision, reason, objection, follow-up and the commit reference start switched on if recorded. Points and shared sources are optional | The decision with its recorded evidence, objection and follow-up |
| Check | The preview shows every carried text in full, the recipients with their models and the answer limit | The same preview as a post |
| Start | **Enter** opens the room and starts its first round. There is no second confirmation | `!glad continue yes` opens a new thread and starts the first round |
| Cancel | **Esc** at any step | `!glad continue no` |
| Navigate | **Shift+K** (Linked rooms) jumps to the decision or to a follow-up | The new thread links to the decided one and back. `!glad continue` alone lists both directions |

On the command line `gladsheim continue ROOM "Question" --recorded` prints the
preview and a code. Repeat the command with `--approve CODE` to open the room,
or with `--cancel`. `gladsheim linked ROOM` lists the decision a room continues
from and its follow-ups. The new working copies use `--root`, then
`GLADSHEIM_WORK`, then the system temporary directory. The command line
resolves relative paths where you run it.

What to expect:

* The decided room is never changed. You can open several follow-ups from it.
* Roles, running sessions, notebook rights, private notes, assignments and the
  checkout stay behind. The commit travels only as a reference.
* A preview is free and starts nothing. It is valid for ten minutes and for
  exactly the content you saw. A newer preview replaces an older one.
* Opening twice with the same approval returns the same room and starts
  nothing again.
* A follow-up opened in the terminal stays local, also for a decision from the
  channel. Share it with **Shift+M** as usual.
* In the channel only a decision recorded there with `!glad decide` can be
  continued. This requires a room bound to that bridge (desktop integration
  enabled). Editing or deleting the request invalidates the preview.
  Points, shared sources and commit references are never shown
  there. For a decision recorded in the terminal the channel answers that you
  continue at the desk, and shows nothing of it.
* The preview must fit one post. If it does not, the channel says so and you
  continue in the terminal.

Messages you may see: "Continue from a decided room" (decide first),
"Approval expired", "Approval was withdrawn" or "Content changed since the
preview" (open the preview again), and "This decision records no …" (that
part was never recorded, switch it off).

### Return to a conversation

After reconnecting, the thread preview shows the first new reply, pending
answers and unresolved points when you have a bookmark. Opening the thread
from the index or a new search takes you to the first unread answer.
Returning to an existing search keeps your place. Use **F9** to jump
to the last answer you marked read. **Shift+L** also works if you have reassigned F9. **]** moves to the next reply.

Press **,** to catch up on new replies and unresolved points. Replies appear
in the order they arrive. A late reply stays unread even if its turn comes
earlier in the room. Enter saves the reading position through the last
reply in that preview. Esc leaves
the bookmark alone. Quitting with **q** at the bottom of an open thread
also saves the position. Replies arriving during the exit dialog still
count as new. Browsing the thread list leaves reading positions alone.
The bookmark belongs to this local owner. It does not certify that anyone
read or understood a message. The CLI equivalents are `catch-up ID` and
`catch-up ID --through JOB`.

### CLI equivalents

With an enabled native engine and your chosen model profiles, try an open
discussion with no reveal step. The example uses POSIX shell syntax.

```sh
THREAD=$(gladsheim chat "Plan a rainy afternoon" --brainstorm --id-only)
gladsheim pair "$THREAD" --a claude:default:low --b codex:gpt-6.3-astra:low
gladsheim wait "$THREAD"
gladsheim show "$THREAD"
gladsheim extend "$THREAD" --turns 4 --hours 2
```

Omit `--brainstorm` for chat. For an independent topic review, use
`gladsheim topic "Should we adopt this?" - < proposal.md`. The CLI
commands `new` and `topic` keep their defaults of four turns and one hour.
Use `--budget` and `--seconds` to change them. Use `challenge --shared-context`
for a room mention. A plain CLI `challenge` keeps the original question
and excludes prior answers unless quoted. It also keeps the new exchange
out of subsequent room prompts. Notes and questions in that answer reach
no other seat, including running sessions using `turn --follow`.
Both kinds appear in the owner's view and detailed decision export.
Only the shared exchange appears in the reader copy.

## Run your first council

Run these commands from the Gladsheim checkout in a POSIX shell.
Replace the example path with an existing local Git repository.
A subdirectory selects the entire enclosing repository at the chosen commit.
Use the repository root explicitly when working inside nested projects.
The optional GLADSHEIM_WORK directory must already exist outside the source.

```sh
export PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH"
# export GLADSHEIM_WORK="$HOME/work"
gladsheim up
REVIEW=$(gladsheim new "What happens at zero remaining turns?" --repo /path/to/repository --budget 3 --id-only)
gladsheim list
gladsheim attach
```

Use the arrow keys to select a review. Enter opens the full text. Tab and
Shift-Tab jump between reviewer turns, including follow-ups. Scroll
with arrows or Page Up and Page Down. End follows new entries, Home jumps
to the question, Esc returns to the list and q detaches. The shell variable
REVIEW holds the ID. The default duration is one hour. Budget counts starts, including
uncertain ones. It does not impose a monetary limit.

```sh
JOB_A=$(gladsheim prompt "$REVIEW" a --id-only)
gladsheim prompt "$REVIEW" a
gladsheim start "$JOB_A"
```

Check the displayed job matches JOB_A before running start. Only
submit the prompt if start reports `"new": true`. Open a fresh reviewer
session in the returned checkout. Give the reviewer just that prompt.

For compatible agents, [the bundled skill](skills/gladsheim-review/SKILL.md)
uses GLADSHEIM_JOB set to the assigned job UUID in the reviewer's environment.
Leave it unset in the owner's terminal.

After a disconnect, press **5** in the room or run
`gladsheim --json progress "$REVIEW"`. Compare the checkpoint with
the one in [Mattermost](integrations/mattermost/README.md#read-a-terminal-review-on-mobile).
This shows the last recorded step, turn budget, deadline and revision.
Check the job state before deciding how to recover. A local receipt
cannot confirm what a provider billed. For scripted follow-ups, pass
`challenge --after LAST_JOB` with the last job you saw to reject a stale turn.

```sh
gladsheim answer "$JOB_A" - < first.txt
JOB_B=$(gladsheim prompt "$REVIEW" b --id-only)
gladsheim prompt "$REVIEW" b
gladsheim start "$JOB_B"
gladsheim answer "$JOB_B" - < second.txt
gladsheim reveal "$REVIEW"
gladsheim challenge "$REVIEW" b "Please check the equality case at zero." --shared-context
FOLLOW_UP=$(gladsheim prompt "$REVIEW" b --id-only)
gladsheim prompt "$REVIEW" b
gladsheim start "$FOLLOW_UP"
gladsheim answer "$FOLLOW_UP" - < correction.txt
gladsheim decide "$REVIEW" "Require a positive balance" "quota.py line 2"
gladsheim export "$REVIEW" > decision.md
gladsheim reading-copy "$REVIEW" > reading.md
gladsheim shutdown
```

Repeat the same handoff for JOB_B and the new FOLLOW_UP job. Both original
answers remain in the record. Use `challenge --criterion` for an additional
independent check at the same commit. Use `revise REVIEW --repo PATH --revision SHA` for a new commit or
`--question TEXT` for a replacement question after reveal. Both require two
remaining turns. The new round inherits the deadline and remaining budget.
For a Git review, supply one to eight `--reviewer` flags to label seats in order. Set the budget to cover all seats. The revision command requires a pair.
Use `decide --owner NAME --scope TEXT --objection TEXT --follow-up TEXT
--acceptance TEXT` alongside the three positional arguments to preserve
the decision context. Labels are self-declared.
Only the owner decides. An export includes released answers and evidence.
Inspect it before sharing.

## Start two local reviewers

Use `gladsheim models claude` or `gladsheim models codex` to discover local
model IDs before choosing the two profiles. These commands start the CLI in
a temporary directory without submitting a prompt. Startup hooks may run.
Only model IDs and supported pilot effort levels are returned. An empty
effort list means unconfirmed. Verify availability in your own account.

Use a trusted synthetic repository and check your account terms, available
models, CLI hooks and local permissions first. This consumes model quota.
Start a separate foreground engine with `gladsheim engine --enable-native`
after shutting down any manual engine on the same home. In another terminal
create a review with `new` and set REVIEW to its ID.

```sh
gladsheim pair "$REVIEW" --a claude:sonnet:low --b codex:gpt-6.1-sol:low
gladsheim wait "$REVIEW" --seconds 120
gladsheim attach
# After both seats finish, inspect their answers together.
gladsheim reveal "$REVIEW"
```

Use `wait` to poll for completed answers or `attach` to watch interactively.
`wait --seconds 0` checks once. A timeout ends polling and leaves jobs
running. Paused, stopped or uncertain reviews return an error. Success
reports the phase and answer count. Only `reveal` opens the blind round.

### Project instructions

Keep the rules for your agents in the project and commit them. Fresh
clients read `AGENTS.md` and `CLAUDE.md` from their working copy. Codex
takes `CLAUDE.md` if there is no `AGENTS.md`. Claude reads both. Neither
gets the owner's personal instructions, skills or hooks, and hooks from
the project stay off. Sessions you connect yourself keep their settings.

### Codex file access

On Linux, macOS and Windows, fresh Codex clients use a private `CODEX_HOME`
per room and seat or per assignment step. They skip the owner's
`~/.codex/AGENTS.md`, skills and MCP servers. Apps, plugins and hooks are off.
Running sessions keep their own settings.

Codex tools can read the working copy and system folders. On macOS these
include `/opt/homebrew` and `/Library/Developer`. On Windows they include
`C:\ProgramData`. Keep `GLADSHEIM_HOME` out of these folders, otherwise the
check below fails and no turn starts. The owner's personal files,
the private login copy and other working copies are off limits. Tools have
no network access. Only a writer can edit the working copy and use a
private temporary folder. Git metadata stays read-only.

Run `gladsheim doctor` to test the sandbox. A failed check blocks the turn.
Update Codex if it lacks permission profiles. Set
`cli_auth_credentials_store = "file"` in the owner's Codex config and run
`codex login` with ChatGPT. Keyring and API key logins cannot start a turn.
The engine refreshes the owner's login if needed before starting Codex.
It removes the copy without a refresh token when the process ends.

### Provider limits

Watch the line below each participant for a **provider limit**. A warning
leaves the answer readable. Even at full usage the current answer can
finish. If the provider refuses a turn, check the affected seat and reset
time (UTC) in the room, `gladsheim show "$REVIEW"` or `!glad status` in
its private thread. For a work order, open its status to see the affected
step. If no reset is reported, check the provider. Inspect uncertain
delivery with `gladsheim recover JOB` before deciding how to continue.
The reset does not resend a request or restore a spent room turn.

Gladsheim uses structured events from native clients. Claude supplies its
own warning level. For Codex, the room warns from 90% usage per reported
window and shows full usage at 100%. Five-hour and weekly windows are
separate. A client can omit these events. A quiet room tells you nothing
about the remaining account balance. `--json show` keeps notices on the
individual jobs in `limits` and lists current ones in `current_limits`.
Both fields are optional.

### Profiles and concurrent starts

Each profile specifies provider, model and effort. The same profile can
occupy both seats. Each starts a separate session. The client checks both
profile formats before submitting A, then B. The two requests can run
concurrently and consume one turn each. The engine can accept A and reject B.
If interrupted, check `gladsheim show "$REVIEW"`. Use `run` for a remaining
ready job. Repeating `pair` on a started review is refused.

A completed turn means an answer arrived. To inspect technical diagnostics
after reveal, run `gladsheim show "$REVIEW"`. A job with `tool_issue: true`
had a tool error, refusal or nonzero command exit. A search with no matches
can set the flag even if the review succeeded. The conversation and Markdown
record omit this flag. Neither its presence nor its absence proves coverage.

### Ask both reviewers after reveal

```sh
gladsheim discuss "$REVIEW" "How should we store model defaults?" --order d20
gladsheim pair "$REVIEW" --a claude:sonnet:low --b codex:gpt-6.1-sol:low
gladsheim wait "$REVIEW"
gladsheim show "$REVIEW"
```

Omit `--order` to use the room's switch (`gladsheim order "$REVIEW" d20`),
or round robin in a review when none is set. Round robin alternates the
starting seat. D20 chooses it by rolling. In either sequential mode, the
second job stays locked until the first answer is recorded. With
`--order together` both can answer immediately. In manual mode use
`prompt`, `start` and `answer` in the displayed order. Inspect `show` after
an interruption. If the first working copy fails its check, fix it and
retry `pair`. The second seat has no automatic start from that attempt.
Resuming a paused room continues approved turns in that room only.
Check `show` again before starting a turn by hand.

The engine keeps the approved order and profiles across restarts. It checks
the pause, stop, deadline and turns left before each start. A restart can
continue from a recorded answer. It never repeats a claimed start.

### Continue one reviewer's session

After reveal, use `challenge` to open a follow-up. Copy the new job ID
from `prompt` and the previous job ID for that seat from `show`.

```sh
gladsheim run "$FOLLOW_UP" claude --model sonnet --effort low --continue-from "$JOB_A"
```

This spends one new turn. Use it only when the audience, account and
permissions are unchanged and the native session has remained private.
The local engine checks the last completed native job on that seat, review,
checkout, revision, criterion, provider, model and effort. It cannot detect
external permission changes or outside edits to the session. Omit the
option for a fresh session. A failed continuation never falls back to
a new submission.

## Assign the implementation and review

### Hand over unfinished work

Tell your running session “let Codex finish this” or use the command
yourself. The checkout needs [work permission](#enable-a-local-writer-and-a-separate-reviewer)
from `gladsheim source allow` and a native engine. A home-wide
`work-policy.json` overrides that permission and blocks this command.

```sh
gladsheim delegate "Finish the installer. The parser is ready. Add help." --repo . --with-edits --criteria "Help lists every option" --to codex
gladsheim delegate "Finish the installer. The parser is ready. Add help." --repo . --with-edits --criteria "Help lists every option" --to codex --approve CODE
```

Use `-` for the task on stdin. Give the goal, progress and remaining steps.
Supply `--criteria TEXT` or `--template NAME` with criteria in your home
configuration. Explicit criteria win. Check the text in the preview and
repeat the same options for approval. Add `--scope TEXT` to narrow the assignment.
Use a provider or a full `provider:model:effort` for `--to` and `--reviewer`.
The required reviewer takes precedence. Otherwise the default reviewer
comes from another provider. When several profiles fit, choose one by name.

The [secret warning](#limit-what-you-share) covers the task, scope,
criteria and included edits as for `second`. The first call starts nothing.
Check the files, profiles, test and its
rights before approving within ten minutes. With `--with-edits`, the
writer starts from a snapshot of your changes, including new files and
deletions. Ignored files stay out. Without it only HEAD and its history
go along. Keep the handed-over files unchanged. Both participants see
the earlier diff. The review, the diff under **8** and the branch you
can adopt cover everything since the original HEAD.

If this home has a Mattermost bridge, the preview tells you about a
channel notice. While the room is local, the bridge mentions you with
only the assignment state, the first eight characters of the room ID
and where to look. A reply to that notice only gets the same hint. Add `--quiet`
to both calls to skip it. Changing the notice or its destination needs
a new preview. Other local assignments stay silent.

The second call opens one room with the task as its question. The default
allows 30 minutes and one correction. Use `--minutes 1` through `240` and
`--fixes 0` through `3`. Each writer and reviewer pair costs two calls.
A project test failure after a writer call uses one correction. A question
can take another call. Answer with `gladsheim work ROOM answer "Your answer"`.
Progress goes to stderr. After `--seconds` (default 540), only the wait ends.
After a lost reply repeat the same command with the same code. A changed
snapshot, plan or permission needs a new preview. Check `gladsheim list`
first if the earlier call may have arrived.

Inspect the result under **8** or with `gladsheim work ROOM status`.
Accept there in the terminal or use `gladsheim work ROOM accept REVISION STAMP`.
Then preview [adoption](#take-accepted-work-into-your-repository) with
`gladsheim adopt branch ROOM`. Nothing is accepted, adopted, pushed or
merged automatically.

### Start from a Git review

In a revealed Git review press **8**. In the original private Mattermost
thread use the same sentence after `!glad work`, or send it directly in
conversation mode. Each name takes the verb of its own clause, in any
order ("Codex implements, Claude reviews"). Without `!glad
work` a sentence counts only if it names Claude or Codex and is no
question or report of finished work ("Claude fixed it yesterday ...");
with seat names (Lead, Second) use `!glad work`. If the roles are unclear
Gladsheim asks instead of guessing.

> Codex, implement the agreed feature. Claude, review it afterwards.

The plan uses the existing decision, Git revision, scope, acceptance criteria
and matching room profiles. The verbs propose the assignment.
The plan uses the review criteria when the decision supplies none.
Use `work REVIEW plan "Codex implement, Claude review" --template NAME`
to take criteria from a home template. `--criteria TEXT` takes precedence.
The preview shows the criteria. Edit them with `work REVIEW set criteria TEXT`.
Separate lines request individual verdicts for up to 20 criteria.
The terminal, `gladsheim work REVIEW status`, export and the acceptance
card show the latest attempt by reviewer. A `pass` with a `not met`
criterion adds an owner note. It leaves acceptance available.

For a bug fix, add `--red-green` to `gladsheim work REVIEW plan` or to both
`delegate` calls. In the terminal enter `on` in the **Red-green** field.
In Mattermost start with `!glad fix red-green` or `!glad work red-green`.
The option is off by default. It needs a configured project test. Changing
it with `work REVIEW set red-green on` or `off` changes the approval stamp.

Check the direction before approving. To request a direct fix, prefix the
instruction with **+** in the terminal or use `!glad fix` in the thread.
If several decisions apply, choose only the reference, e.g. `reference p2`.
A point reference records the assessment version and a fingerprint of its
question, criterion, additional text and commit. The assignment includes the
claim, criterion and evidence. Additional text stays in the room. A new
assessment invalidates the draft. If the point and room commits differ,
the preview shows both. Choose a full commit as the base before approval.
The point commit needs a clean working copy in this room.
Use `gladsheim work REVIEW set base SHA` or `!glad adjust base SHA`.
Gladsheim checks project permissions for that commit.

The terminal collects missing values in one form. Use **F2** for Claude or **F3** for Codex in a profile field. A saved draft survives leaving the room. Press **8** again or use `!glad work`.

During an assignment, `!glad work` shows the current step and the time
since the last sign of activity. The bridge edits the status in place.
A blind room shows only the step count.

* Edit a single field with **Esc** at the preview or `!glad adjust fixes 0`.
  Use `writer`, `reviewer`, `reference`, `base`, `criteria`, `scope`, `tests`,
  `fixes`, `budget` or `minutes`. In an eight-person review, for example,
  choose `writer H` and `reviewer C`. The letters A–H always refer to seats.
  In Mattermost use `!glad adjust writer H` in the same thread. Check the
  actual profiles in the updated preview. Each role starts a fresh session.
  Supply a full profile in the terminal for a missing client. A private
  draft stays in the terminal. To discard a draft use `drop` or `!glad drop`.
* The thread accepts `!glad decide Decision | Evidence | Objection | Criteria | Scope`.
  The final three fields are optional in order. A review decision and a
  work authorization are separate.
* Approve the complete plan once with **Enter** or ✅ on the current bot
  preview within ten minutes. Every edit invalidates older previews.
  The preview labels each run. **Enter rehearse only** simulates the handovers with synthetic results by default. It
  starts no provider and changes no checkout. Inspect the result with
  `gladsheim work REVIEW status`.

CLI equivalent for the review owner

```sh
gladsheim work "$REVIEW" plan "Codex implement, Claude review"
gladsheim work "$REVIEW" set criteria "Show an installer example"
gladsheim work "$REVIEW" status
gladsheim work "$REVIEW" approve "$STAMP"
```

### Enable a local writer and a separate reviewer

Use a private, persistent home outside the system temp directory. Start
the engine with `--enable-native`. The owner permits work per project on
the engine host, naming the allowed profiles, an optional mandatory
reviewer and the project's own test command:

```sh
gladsheim source local app ~/src/app          # or: source add app URL
gladsheim source allow app \
  --profile codex:YOUR_MODEL:high --profile claude:sonnet:high \
  --reviewer claude:sonnet:high --test-minutes 15 -- cargo test --locked
gladsheim source revoke app                   # stops at the next step
```

Use `--review-files PATH=PROFILE` up to eight times. Each profile must
also appear under `--profile`. Give a relative file or directory without
a trailing slash. The same path rules apply as for `files`. A directory
matches everything below it. A review rule grants no write access.

```sh
gladsheim source allow app \
  --profile codex:YOUR_MODEL:high --profile claude:sonnet:high \
  --profile codex:gpt-6.3-astra:high --profile claude:opus:high \
  --reviewer claude:sonnet:high \
  --review-files core=codex:gpt-6.3-astra:high \
  --review-files scripts/deploy.sh=claude:opus:high -- cargo test --locked
```

Check the rules with `gladsheim source list`. Update the engine and clients
together. An older engine can ignore stored file rules. Keep this home on
the updated engine once you use them.

A room whose commit is contained in exactly one permitted project uses that
permission. The preview then says **native** and names the project, the
test, recipients, base, time and turn budget. One approval covers the
displayed handovers. Revoking or changing the permission stops subsequent
starts, and acceptance of an older revision. A pending rehearsal cannot
become a native run. A `work-policy.json` in the home (fields `profiles`,
`required_reviewer`, optional `base`, `files`, `test`, `test_minutes`)
still overrides the project permission for every project in that home.
It accepts the same rules as a list of strings, for example
`"review_files": ["core=codex:gpt-6.3-astra:high"]`. Changing a rule
invalidates approval.

The writer works in a new private Git clone without remote: Claude with
Read, Edit, Write, Glob and Grep and no shell, Codex in its
`workspace-write` sandbox, which must report no network access and no
writable roots outside the clone. It must not commit. The writer returns
one nonempty summary or a question for the owner. Each reply must contain
exactly one JSON object valid for that role. A sentence or code fence around
it is fine. A missing or ambiguous reply holds the assignment.
Gladsheim saves allowed edits before a question in the private working copy.
The next writer continues there. Tests and review wait for a finished change.
On success Gladsheim removes ignored build output. It checks that the
clone's Git settings
(config, info, hooks, HEAD) are unchanged, stages all changes and refuses
files in dot directories, agent instruction files (`CLAUDE.md`,
`AGENTS.md` and variants) or anything outside `files`, links and
submodules. It runs `git diff --cached --check`, commits locally and runs
the owner's test command in that clone with the time limit.

Before the first writer call, the assignment worker runs the configured
project test on a separate copy of the base. For `delegate --with-edits`
this includes the session's edits. A failure may be the bug to fix.
The writer gets the command and output tail as untrusted evidence. The
work view, `delegate` and the linked thread flag the existing failure.
A test that cannot start or runs out of time holds the assignment before
any model call.

With `--red-green`, after the writer passes the project test, Gladsheim
runs the same command once more on a private copy of the review base.
It applies only the changed test files, including deletions. The same
permissions, sandbox, time limit and assignment controls apply.
For `delegate --with-edits` the review base is the original HEAD.

- **proven** means the project test fails without the change. A build failure counts.
- **not proven** means it passes there too. This and **no test files changed**
  each use one correction. With none left, the assignment holds.
- **could not run** goes to the reviewers and owner. Review can continue.

The record keeps the result and output tail for each attempt.

**The project test runs code the model wrote** (tests, build scripts,
package hooks). On Linux it runs under bubblewrap: no network, only the
system paths (`/nix`, `/usr`, `/bin`, `/lib`, `/etc`, `/opt`) readable, so
other host data such as `/srv` stays out, the home directory hidden, `/run` (service sockets such as Docker or D-Bus) and
the nix daemon socket hidden, a private `/tmp`, only `PATH`, `LANG`,
`LC_ALL`, `TZ` and `TERM` from the environment, write access only to the
clone and `.git` read-only. A dependency cache can be made readable with
`--test-read PATH` (repeatable, e.g. `~/.cargo/registry`); the test must
then run offline (`cargo test --offline`). A path in the home outside the
known caches is refused if anything inside is hidden (`.env`, `.git`). Without
`bwrap` on the engine host the test is refused, unless the owner passes
`--unsandboxed-test` to `source allow`; then it runs with network and the
owner's account, still with the minimal environment, and the test summary
says *unsandboxed*. Ignored files the writer left behind are removed before the
commit and named in the record (`dropped_ignored`). Build output is
removed afterwards; a test that changes tracked files
stops the work, and stopping the work or its deadline ends a running
test. A failing test on a writer's change sends the command and output
tail back to the same writer. It uses one correction just like a **fix**.
Only a passing revision goes to review. A timeout, interrupted test,
start failure or exhausted limit holds the assignment. Inspect the output
tail with **8** or `gladsheim work REVIEW status`. Stop the attempt and plan
again if needed. After the tests pass, Gladsheim compares
the entire candidate with the approved base. Deleted files and both names
of a rename count. The plan's reviewer goes first. Each additional matching
profile reviews once, even if several rules match. Each reviewer starts
as a fresh client and sees no other verdict on this commit. Each gets
a separate read-only checkout at that exact commit, the diff, criteria,
test summary and output tail. The writer's summary stays with the owner.
Read it in the room, under **8** or at acceptance. Acceptance checks the
recorded test result for that commit again. No automated push or adoption occurs. A
project is matched by its commit: a mirror that contains the same commit
counts as the same project.

Closing the TUI leaves the engine running. Open the same room and press
**8** for details, the diff and controls. In the thread use `!glad work`,
`!glad work pause`, `!glad work resume` or `!glad work stop`. Pause takes
effect before the next handover. It interrupts a running base test.
Resume restarts an interrupted base test and keeps the original deadline.
Stopping cannot recall a remote request.
A missing receipt requires investigation. Inspect the retained checkout
under `implementations/` using the path in `gladsheim work REVIEW status`.
Copy it separately when moving a home. A cancelled assignment keeps its
registered working copies. The engine refuses shutdown until the active
step finishes.

In a linked room the bridge mentions you in the assignment thread when
the assignment is complete, held or uncertain. This also applies to an
assignment started with `gladsheim work`. The notice shows the short task,
writer, required reviewers and verdicts, project test and next step.
Use `!glad work` for details. Corrections in progress, pauses, acceptance
and cancellation send no notice.

### Correct and review again

A **fix** verdict sends the finding and its commit back to the original
writer. The writer uses the same checkout. A new review receives a fresh
copy of the revised commit, the full diff from the approved base, the
previous finding and the new test result. Gladsheim checks the policy,
roles, time and budget before each start. The default allows one correction
and four total calls. With file rules the preview budgets one writer and
every possible distinct reviewer for each attempt, up to 40 calls with
three corrections. Set **fixes** to zero for one attempt. A custom **budget**
is a hard limit. A correction requires at least two calls left. If the
tested candidate needs more reviews than fit, the assignment stops before
the first review. The first **fix** ends that attempt. After a correction,
Gladsheim matches the files again and starts all required reviews afresh.
Changed rights or a failed file check leave the assignment with its owner.

A writer or reviewer can ask the owner a question. The assignment stays
`held` with `awaiting_answer` set. Read the question under **8**, press
**Enter** and type `answer TEXT`. In the original thread use
`!glad work answer Text`. From the command line use
`gladsheim work ROOM answer "Your answer"`. For scripts, pass
`--expected STAMP` with `result.answer_stamp` from `work ROOM status`.
Each question accepts one answer. The history and export keep both.

The same role and profile get the question and answer in a fresh call.
It costs one approved call. Gladsheim refuses if too few calls remain
to finish. It adds the time spent waiting for the owner to the deadline.
An ordinary pause adds no time. The approved scope, files, profiles and
permissions still apply. Assignments from older builds keep their original
rules for questions and failed tests.

For a `question` verdict, the reviewer gives a `reason`. For `requirements`,
answer the requirement. For `permission`, clarify what the current permission
allows. To extend it, stop and approve a new plan. For `environment`,
repair the environment and answer or start again. Read the question for
`other`. Missing or unknown reasons count as `other`.

Each reviewer returns a JSON `coverage` string with the same `CHECKED:`
and `NOT CHECKED:` lines. The result shows these next to the verdict.
Older results and missing coverage do not prevent acceptance.

Open **8**, read the results and press **Enter** for controls. After a
pass from every required reviewer and a passing test on the same commit,
type **accept** to record acceptance in this home, or
**stop** to decline. The checkout must still match the approved commit.
The source repository stays untouched. In chat, inspect with `!glad work`.

In the original assignment thread, send `!glad work accept`. Read the diff
from the approved base to the reviewed commit. Check the files, line counts,
project test, each reviewer's verdict and reason, and limits on the card.
Before the diff, the terminal, CLI and acceptance card list changed test
files with line counts. Deleted files come first, then files that lost more
lines than they gained. Gladsheim looks for `test`, `tests`, `spec` and
`__tests__` directories and names like `test_*`, `*_test.*`, `*.test.*`
and `*.spec.*`. It flags new skip markers. Reviewers get the same list
and check for weakened tests. The list alone never blocks acceptance.
If the diff needs more than four posts, the card lists the files and the number of omitted
lines. Read the full diff under **8** in the terminal. You can still accept
with ✅ on the latest card within ten minutes. Use `!glad work stop` to decline.

Final acceptance is local to the owner. For the CLI use
`gladsheim work REVIEW accept REVISION STAMP` with the reviewed revision
and current mandate from `status`. Use `gladsheim work REVIEW history`
to compare previous verdicts and the owner's recorded decisions.

Add `--reason "The migration test covers the risk"` to the acceptance
command or fill in the optional reason in the terminal. The reason stays
with the acceptance in the record, `why`, the export and the adoption preview.

### Take accepted work into your repository

After acceptance, open **8** again and type **adopt**. Gladsheim offers the
accepted commit, your registered checkout and a branch name, shows a preview
and creates the branch after you confirm. Your files, your other branches and
every remote stay as they are. Nothing is merged or pushed.

```sh
gladsheim adopt branch "$REVIEW"                    # preview, ends with the next command
gladsheim adopt branch "$REVIEW" --source app --branch accepted-1a2b3c4d --approve CODE
gladsheim adopt handover "$REVIEW"                  # push and pull request commands to run yourself
```

The pull request includes the criteria, project test and result, red-green
result if requested, each required review and its coverage, the correction
count, short questions and owner answers, and the acceptance reason when
available. Only the accepted assignment supplies this evidence.
The handover masks likely secrets in the pull request title and body.
Check the warning and edit the text before running the command.

In the work thread use `!glad work adopt` and `!glad work handover`. If the
target branch moved on, the preview names the conflicting files and a safe
way to resolve them. The resolved commit is a new revision and needs its own
review. Details: [Git handover](docs/git-handover.md).

## Control and recovery

- `history REVIEW` lists lifecycle events in review order. Use `--json`
  for stable event IDs, review positions, timestamps, job references and
  the initiating role. Roles label the local code path. They do not prove
  human identity. Older events have version 0 and an unknown actor.
  An addition shows its turn, current state and text after reveal.
  Original questions, answers and tool payloads stay out of this view.

- `pause REVIEW` prevents new starts. A running turn may finish.
  `resume REVIEW` cannot clear uncertainty.
- `lost JOB` marks a reservation uncertain and pauses the review.
  A pause after a delivery failure drops any waiting question.
  Resuming the room does not restore it.
  `recover JOB --mode manual` shows the review, commit, remaining budget
  and up to twelve recent job events in order. It omits prompt text,
  answers and session identifiers. Times are Unix seconds. The default native
  mode also checks the Codex thread when available. Claude live status
  remains unknown. Optional `--mode native-atuin` checks a captured user
  prompt against the harness, session, job and commit locally. A match
  cannot establish completion. Recovery never retries.
- On restart the local engine releases a queued turn only if the worker
  never claimed it and no session was recorded. The review stays paused.
  Inspect it before resuming. Claimed turns keep their budget charge.
  On restart the engine can mark a worker finished only if it stored the
  fresh client's answer and completed delivery. An interrupted turn with
  no answer leaves an active worker unknown. If `local_worker` is `unknown`,
  first verify that the client process has ended. The owner can
  then run `gladsheim recover JOB --ended`. This records the confirmation
  in the event log and marks the client as finished. It leaves delivery
  unchanged and never resends anything.
- Verify the original job, commit and transcript before entering a late
  answer with `gladsheim answer JOB - < checked.txt`. A running native
  turn rejects manual answers. After an interruption the export labels
  a manual recovery. For an unknown client, confirm its end with
  `recover JOB --ended` before entering an answer. Resume explicitly or
  stop the review.
  `stop REVIEW` closes the review. The engine checks for a stop before
  completing the request to the client. If Codex confirms a start late,
  the engine asks it to interrupt that turn. It attempts to terminate
  the process group on Unix and the direct child on Windows. Detached
  helpers and remote activity may survive.
- `new --checkpoints off|manual|agent|automatic|hybrid` controls progress
  notes. Automatic snapshots record lifecycle metadata. Agent notes and
  proposals stay hidden until reveal. Use `notes REVIEW` to see them.
- Use `--json` for the versioned success envelope. Errors go to stderr
  with a nonzero exit status. Use `gladsheim help` for commands.

## Save a closed review checkout

Use a job ID from a decided, stopped or superseded review. Make sure all
writers have stopped, including any detached agent processes. Choose an
existing private directory outside the checkout and system temp storage.
The snapshot includes ignored files, which may contain secrets.

```sh
gladsheim checkout "$JOB"
gladsheim snapshot "$JOB" "$PRIVATE_BACKUPS"
# Keep the returned directory and SHA-256 receipt separately.
gladsheim verify-snapshot "$JOB" "$DIRECTORY" "$SHA256"
gladsheim restore "$DIRECTORY" "$SHA256" "$PRIVATE_RECOVERY"
```

Verification compares current worktree files with the saved copy. Later
edits or a damaged copy cause a nonzero exit. Git history, refs and
uncommitted index state are outside this comparison. Nothing is deleted.

Restore checks the manifest and file contents, then creates a fresh
directory. It never overwrites the original checkout. The result is a
file tree without Git history. The base revision identifies the original
review and may differ from edited files. Symbolic links, nested repositories
and special files are unsupported. Copies stay on disk until you remove
them. This local tool assumes trusted, idle files and private storage.
For the database and full workspaces use the offline backup command. Protect both types of copy with filesystem encryption.

### Recover unpublished Git work

When you need local commits, staged content or ignored files, use a full
rescue. `rescue list` shows checkouts of closed reviews and of stopped or
cancelled implementations. Saving works while the engine runs: the copy is
checked against the tree before and after. Stop writers first. Keep the
original work root setting. Choose private, durable storage outside the checkout. The copy
includes Git configuration, history, ignored files and potentially secrets.
Use only trusted, idle, self-contained repositories. Keep the returned
directory and digest in a separate location.

```sh
gladsheim rescue list
gladsheim rescue save "$JOB" "$PRIVATE_BACKUPS"
gladsheim rescue browse "$PRIVATE_RECOVERY"
```

Select a saved question by number to see its commit, changed paths and
destination. Enter cancels. **y** restores into a new directory and opens
the original review. The old checkout and the recovered files stay separate.
The picker uses receipts in the original home's `rescues/` directory.
On another machine use the independent receipt. The file restore also works
without the review database. Reopening the conversation needs that database.

```sh
gladsheim rescue restore "$DIRECTORY" "$SHA256" "$PRIVATE_RECOVERY"
gladsheim rescue quarantine "$DIRECTORY" "$SHA256"
gladsheim rescue purge "$DIRECTORY" "$SHA256"
```

These three commands preview changes. Repeat only the intended operation with
`--approve HASH` from its preview. Quarantine requires a closed review, an
idle engine, the original private home and a matching full copy. By default
it waits 90 days since the review's last event. Purge verifies the independent
copy again and can remove only the unchanged quarantine after another 30 days.
Quarantine stays on the same file system as the working copy. You can
retry a failed move with the same rescue receipt.
Set `--days` independently on each command. Neither command deletes the rescue.
Retain the rescue, receipts and quarantine separately from offline home backups.
The operating system can evict temporary files earlier. Move important work
out of temporary storage promptly.

## Trust and data

The OS account is the trust boundary. Job scope limits cooperative clients.
Another process running as the same user can bypass that scope and read
the SQLite file. Private first answers are hidden in the ordinary interface.
[Codex file access](#codex-file-access) limits fresh clients. Independent
model memory is never guaranteed. Each Git
working copy receives only the selected commit and its history. Local edits
stay out unless you select a snapshot that includes them. Use repositories
you trust. The pilot declines trees with submodule entries or Git LFS filter
declarations because it cannot supply those dependencies.

State lives under GLADSHEIM_HOME (default ~/.gladsheim on Unix) in plaintext.
Set this to a private absolute directory. Each reviewer gets a separate
clone under GLADSHEIM_WORK or the system temp directory. The pilot retains
these directories. Inspect them for local changes before removing them.
Temporary storage can disappear on restart. Keep all work read-only.

See [native tests and limits](docs/verification.md) before trying the
experimental adapters. Results apply to the build, host and client versions
tested. Check the [Windows trial limits](#windows-11-with-powershell) before
depending on a Windows build.

## Bring one question from Atuin

To bring just one question into a discussion, start a draft and press
**F4**, then **i**. Choose Atuin, a Claude Code JSONL file or a Codex JSONL
file. Select a message or record, text block and line range. Check the
recipients and passage. Esc takes you back to the same selection. For
example, select `2-8` and omit `3,5-6` to share only lines 2, 4, 7 and 8.
Esc again cancels. Enter attaches the preview to the draft. Check **F6**
again if you change recipients. Sending the main draft shares the selection.

The label records prior discussion and the source client when known.
It does not establish that the current model personally saw the material.
The source file path, session identifier and omitted lines stay out of
the attachment. Removing the source with **F4**, its number and Delete
stops attaching it to new prompts after sending the updated setup. Earlier
copies and replies quoting it can remain. Start a fresh room if you need
to exclude that history. To keep a decision locally use **d** then **e**.
Publishing to a vault is a separate choice.

To review a Git project with the passage as your opening question,
from a trusted Git repository run `gladsheim excerpt SESSION_UUID 2 3-5`.
This previews lines 3 through 5 of the first text block in message 2.
Use `--block N` to choose another block. Numbers start at one. Only user and
assistant text is accepted. Atuin returns the thread to the local client.
The client shows the selected lines, repository, commit and SHA-256 digest.

Inspect the preview. Repeat the command with `--approve DIGEST` to create
a local review with that text as its question. The digest covers the selected
text, coordinates, working directory and exact commit. If HEAD moves before
approval, preview again. Both checkouts use the approved commit.
This step sends no model request and never imports the rest of the thread.

The pilot reports `trusted` isolation. Set GLADSHEIM_MIN_ISOLATION on the
engine or client to require a minimum. Any value other than `trusted`
(including `restricted` and `isolated`) blocks new work before cloning
or launching. This includes opening a follow-up room and starting queued
assignments. Existing reviews remain available for inspection and stop.
This local setting assumes a cooperative owner.

## Keep decisions and maintain a local home

### Use a Markdown knowledge base

Configure an existing directory in your owner config.toml. Both permissions
default to false. These permissions apply to the knowledge commands. They
are not a sandbox for the operating system account or a file picked by hand.

    [knowledge]
    root = "/absolute/path/to/notes"
    read = true
    write = false

Use gladsheim knowledge read note.md to read one file. With write enabled,
gladsheim knowledge publish ID decisions/name.md previews the exact export
of a human decision. Repeat with --approve HASH to create a new note. Existing
directories must be trusted and stable. Existing files are never replaced.

#### Let reviewers use different parts of a notebook

In a local owner room press **6**. Choose **Set note access**, a seat, one
Markdown file and a profile. A grant applies to this room only. For example,
to let A propose a replacement while B can only consult the same file, set
both global switches above to true and use the following commands with the
profiles you actually run.

    gladsheim knowledge grant ID a claude:sonnet:low plan.md propose
    gladsheim knowledge grant ID b codex:gpt-6.3-astra:medium plan.md read
    gladsheim knowledge rights ID

Select a grant to change or remove it. In the CLI repeat the grant with
`none` to revoke it. An agent needs the current room, seat, provider, model,
effort, job scope and checkout. Check-only excerpts do not get notebook
access. The engine reads the ceiling from the owner's home configuration.
Choose a fresh session after changing rights. A new group gets no grants.
Changing the session ID on a seat or linking the room to Mattermost
disables prior grants. Check **6** and grant access again only where needed.
On upgrade, an already linked room or a room with an identified session
also requires fresh grants. An old proposal stays rejectable, but it can
no longer be approved. A fresh turn is required to use new rights.
Do not paste confidential material into a shared reply. Revocation cannot
withdraw copies already seen.

| Permission | What a scoped helper can do |
|---|---|
| read | Consult this one file |
| propose | Read and submit a replacement. Press 6 after reveal to compare the original, target and new text. Keep pending, reject or save. |
| append | Read and add exact text at the end after reveal, without a separate human approval |
| write | Read, create or replace the entire file after reveal, without a separate human approval |

A grant sends the note's full text with the prompt of every started turn of
that seat and profile in this room: the text leaves the machine to the chosen
provider. Point checks of a selected excerpt get no note. A started client
hands in a change only as a block with this turn's marker at the end of its
answer; quoted or unmarked blocks are ordinary text, a broken block saves
nothing. If the note changed after the client read it, append and write
become a proposal for owner review. The engine handles changes to each
note one at a time. If two clients read the same version, the second
change goes to the owner for review.
Grants do not unlock shell tools inside a read-only model client or isolate
processes that already have direct OS access. Use a private, trusted exchange
directory with a single writer. A check before replacement catches intervening
edits but cannot exclude a concurrent external filesystem change. A replacement
uses a new file, so keep external ACLs and synchronization in mind.

For CLI review, use `knowledge inspect TICKET` from the owner terminal. Repeat
with `--reject` or `--approve HASH`. Check `knowledge rights ID` after a lost
response. An uncertain change needs manual inspection of the file. The engine
accepts one submission per job and note. Changing the original or revoking the
grant invalidates approval. Job receipts and submitted text stay in local state.

#### Choose what to remember

Press **6**, then **Checkpoints**, or use `gladsheim checkpoints ID MODE`.
The default `off` keeps job receipts for recovery. `manual` lets you save
a local checkpoint. `agent` lets assigned reviewers save progress. `automatic`
records status on pause, uncertainty, reveal, decision and stop. `hybrid`
combines all three. Switching modes retains earlier notes. `gladsheim notes ID`
and **Saved checkpoints** show reviewer notes only after reveal. These records
remain local even if a notebook is enabled.

For Obsidian set root to the vault or one of its folders. In the composer
press F4 then f and type vault:Folder/Note.md. Select a line range and review
the excerpt. No automatic traversal of links, embeds or other notes occurs.

To reuse a previous decision in a new room use F4 then d. Select a decided
thread and inspect the snapshot. It includes the revision and supporting
evidence. The original conversation, owner field and worktree stay behind.

Preview a single session excerpt with gladsheim import claude FILE 7 --lines 2-4.
For claude or codex, 7 selects the physical JSONL record. For atuin supply
a session identifier and a message number. Use --block for a different text
block. Use --omit 3,5-6 to exclude original line numbers within the range.
Inspect the selected lines for sensitive data. Repeat with --approve
HASH to create a manual topic. This starts no models and imports no checkout.

To supersede a published decision, use knowledge publish NEW_ID new.md
--supersedes old.md. This requires both permissions. Each version records
the predecessor path and its SHA-256. A changed predecessor needs a new
preview. The original file stays intact. Concurrent successors can coexist.

After reveal, `gladsheim usage ID` and the detailed answer show which models
Claude reported. For example, `sonnet · answered by claude-sonnet-5-6`
shows how the name resolved. The result takes precedence over the initial
model. A different model family triggers a warning. Codex verifies the
requested model. The tally still groups by the requested profile.

The terminal and `gladsheim usage ID` show context per seat and turn after
reveal. Codex reports the last request and the model window. For Claude,
Gladsheim uses the last main request and the window for its model.
The command marks missing data with a dash, the terminal leaves it out. A turn marks any compaction the client reported.
Gladsheim never estimates context use or requests compaction.

The usage report also shows provider-reported counters. Null
means unavailable. Codex session totals may overlap after a resume. A
reported USD amount is a provider estimate, not a subscription balance.

#### Tally usage

`gladsheim tally [--days N] [--json]` groups finished room answers by
`provider:model:effort` as used for each turn. It also counts assignment
steps as writer and reviewer, pass, fix and question verdicts, turns with
tool problems and turns that ended without an answer. The time filter uses
the original turn start. Assignment steps share the assignment start time
because the record has no individual step times.

Usage includes interrupted turns and superseded or stopped rooms. Input
includes cached input. For Claude it adds ordinary input, cache writes and
cache reads. For Codex it uses the reported total. Cached counts reads only.
A resumed session keeps counting in the client: Codex tokens and the
Claude cost. The tally subtracts the previous turn of that session.
Only reported values contribute. A dash means unavailable (`null` in JSON).
Gladsheim never estimates a price.

Use knowledge digest ID digest.md for a short summary of shared turns.
Private answers stay out. Each excerpt links to its turn. The decision field stays
empty until a human decides. Read the preview before repeating with
--approve HASH. The summary creates no model calls.

### Back up and restore locally

Stop the engine with gladsheim shutdown and let all workers finish. Keep
the home and checkouts quiescent. Run gladsheim backup PARENT on a trusted
local filesystem outside the workspaces. Save the returned SHA-256 separately.
The private backup contains the SQLite database, global, project and retention
configuration, private Codex session history and registered Git checkouts
including implementation copies and ignored files. Protect it like the source
and conversation history. External notes and CLI credentials are excluded.
Missing worktrees, links and special files can prevent a complete backup.

Run gladsheim restore-home DIRECTORY SHA256 PARENT on the same platform.
Set GLADSHEIM_HOME to the returned new directory, inspect provider settings
and external paths, then start the engine. Unfinished rooms and queued assignments start paused. Chat deliveries
awaiting publication are held. Fresh clients start new sessions in the
restored home. Verify authority and grant note access again.
No previous home is overwritten. Verify with show ID before resuming.

This build uses protocol 24 and database schema 16. Check the installed
binary with `gladsheim compatibility`. Follow the
[upgrade and rollback guide](docs/update.md) before starting a new
engine. It migrates older
supported databases in a transaction on first open and refuses newer
schemas. Keep the previous binary and an offline backup together.
If an upgrade fails, keep the original files together, including SQLite
sidecars. Do not edit the version marker. Restore a verified copy to a
separate directory before retrying.

To trace a job or apply separate periods for conversations, decisions and
evidence, see [data flows and recovery](docs/data.md). Start with
`gladsheim retention TICKET --inventory` while the engine is stopped.

For offline checkout quarantine, set GLADSHEIM_WORK explicitly and preview with
gladsheim retire --days 90. Only clean direct child checkouts of closed
rooms qualify. Repeat with --approve HASH to move those directories into
quarantine and detach them from future backups. Room history is retained.
Keep a backup first. Inspect the quarantine before manually deleting files.
After an interruption, the next engine start or offline backup returns
working copies whose move did not commit. Leave `pending-moves.json` in
place for recovery. No timer removes working copies.

Use `gladsheim doctor --paths` locally to locate settings, history and the default work directory for this account. Omit `--paths` before sharing diagnostics. Use `gladsheim --json doctor` in scripts.

Run gladsheim doctor before setup or while troubleshooting. It reports
local prerequisites, configuration validity, engine reachability and SQLite
header version without creating a home. If Codex is installed it runs a
local sandbox check without a login or model request. It creates a short-lived workspace
to check writing, renaming and deletion. Before cloning, the engine compares
space available on that host with an estimate for all copies. Each copy
includes the local Git store, the pinned tree, 4 KiB per entry, 20% headroom
and 2 MiB for metadata. Unknown sizes stop preparation. Actual allocation,
compression and quotas can differ. The check reserves no space. A failed
second clone discards the temporary copies before any reviewer starts. A binary on PATH does not establish
authentication. The header alone cannot verify a database or pending WAL.

## Developer checks

Run `bash scripts/check.sh` with Rust, Clippy, rustfmt, a C compiler, Git
and Python 3 available. The script uses a separate Cargo target directory
by default. Keep the compiler and Clippy from the same package set.
On NixOS the complete check runs with

```sh
nix shell nixpkgs#cargo nixpkgs#rustc nixpkgs#rustfmt nixpkgs#clippy nixpkgs#gcc nixpkgs#git nixpkgs#python3 -c bash scripts/check.sh
```

The optional Atuin check uses temporary configuration and test messages.
The suite uses executable fixtures for model traffic and never executes
the signed-in native probe. Run that separately as described in the log.

### Private local packages

Build the release binary with `cargo build --locked --release` on the target
or with a matching cross toolchain. Run
`python3 scripts/package.py BINARY TARGET EXISTING_DIRECTORY`. Supported labels are linux-x86_64-musl,
nixos-x86_64, macos-arm64 and windows-x86_64. The label is supplied by the
builder. Verify the architecture and run doctor on the intended system.
The native NixOS build references its store. Use the static musl binary
for a standalone Linux installation. Keep the printed archive digest
separately. Check SHA256SUMS after extraction and preserve executable bits.
These local ZIPs contain both skills. The builder signs them separately when a trusted key is available.

## License and credit

[Ronny Fauth](AUTHORS) created Gladsheim as part of Gyllir. The
[Mozilla Public License 2.0](LICENSE) permits personal and commercial use.
You can run and adapt Gladsheim internally without publishing changes.
When distributing binaries outside your organization, tell recipients
how to obtain the covered source, including changes to MPL-covered files.

We appreciate [visible credit](ATTRIBUTION.md) in products that include
Gladsheim. This is voluntary. See also [project names and logos](TRADEMARKS.md)
and the [security policy](SECURITY.md).
