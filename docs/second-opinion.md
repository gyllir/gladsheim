# Second opinions and handover

Ask one other agent from your running session. To bring two running
sessions into the same conversation, give each a seat. To pass on the
implementation, hand over the unfinished work.

**Contents**

- [Call in a second opinion while you work](#call-in-a-second-opinion-while-you-work)
- [Hand over unfinished work](#hand-over-unfinished-work)
- [Seat a running agent session](#seat-a-running-agent-session)
  - [Check for a listener](#check-for-a-listener)
  - [Report to the room](#report-to-the-room)
  - [Set up a Stop hook](#set-up-a-stop-hook)
- [Address another participant](#address-another-participant)

## Call in a second opinion while you work

Tell the session you work in, for example Claude Code: “Get a second
opinion from Codex.” With the [operations skill](../skills/gladsheim-ops/SKILL.md)
installed it writes the question, shows you what would be sent and to whom,
and brings the answer back once you agree. By hand it is the same command.

```sh
gladsheim second "Can a job start at zero remaining turns?" --client codex
gladsheim second "Can a job start at zero remaining turns?" --client codex --approve CODE
```

The first call is a preview and sends nothing. Check the
[secret warning](sources.md#limit-what-you-share) before approving. With `--with-edits`
Gladsheim checks the included text files, even new files missing from
`.gitignore`. It skips binary files. For committed history it checks only
the supplied diff. The checkout and its history may contain other secrets. If the running session and
the fresh client use the same provider, the preview warns that they may
share blind spots. An unknown session gets no warning.

The second sends the approved material and waits for the answer. Repeating it after a
lost connection asks nobody twice. The result names the client that answered.
For a manual answer, JSON shows `client` as `manual`. If the responding
client differs from the requested one, `requested_client` gives the
original profile. Stopping the room cancels a queued turn and ends the wait.
While waiting, Gladsheim prints the other agent's current step on stderr.
It reports empty answers, oversized output, timeouts and sign-in failures when the client identifies them. A tool error adds a
warning to the answer and sets `tool_issue` in JSON. It never triggers a
retry. If the code no longer fits by then, look
for the room with `gladsheim list` before you ask again. This needs a running
[native engine](reviews.md#start-two-local-reviewers) with protocol 28 under the same
account and `GLADSHEIM_HOME`.

| Add | Effect |
|---|---|
| `--client codex` | Takes that provider's profile from your [defaults](reviews.md#reuse-roles-and-models). A full `provider:model:effort` works too. Without it participant B's profile answers. |
| `--issue URL` | Quote a public GitHub issue or pull request in a new room. Repeat the same URLs with `--approve CODE`. The engine keeps the preview snapshot and sends it without fetching again. |
| `--view "My answer"` | Records your session's own answer. The other agent starts first and does not see it. A later question with `--room` shows it. |
| `--view "My answer" --challenge` | The other agent reads that answer and can attack it. |
| `--repo .` | Hands over a copy of the current commit with its history. Uncommitted changes stay out, and the preview counts them. |
| `--repo . --with-edits` | Also hands over uncommitted edits, deletions and new files, except those Git ignores. The preview names each file. The preview stores nothing. If a file changes before you approve, preview again. Up to 64 MiB; a nested Git repository has to be ignored first. Your checkout, index and branches stay as they are. The other agent also gets the diff since your last commit. |
| `--repo . --vm` | Lets the other agent run commands and tests in a [disposable virtual machine](reviews.md#run-commands-in-a-virtual-machine). |
| `--repo . --test` | Runs the permitted [project test](reviews.md#review-a-change) on that commit before asking, after its [setup](assignments.md#prepare-a-fresh-checkout) if there is one. With `--with-edits`, the test runs on the approved snapshot of the registered checkout. Check the commands and time limit in the preview. |
| `--repo . --base main` | Also hands over the diff since the work left that branch or commit. |
| `--room ROOM` | Asks again in the same room. The other agent reads the room's history and whatever participant B may already read there. |

For `--room`, the preview checks the opening review question, acceptance
criteria and supplied Git diff for secrets. It shows the opening question
with matches masked, along with the Git room's VM
setting. Preview again if that setting, the shared history, roles, sources,
note access, note text or exchange limit changes. The engine checks the note
text in the final prompt before starting the fresh client. If a note changes
while the turn is being prepared, the turn stays ready. Pass it before
asking again. You can retrieve the answer even if a running session now
holds B. Retrieval leaves seat, VM and exchange settings in place.
If the room stops after the answer arrives, repeat the approved command
while the code is valid to retrieve that answer. Other replies stay hidden.

If a connection drops or Docker Sandboxes is unavailable before the VM
is enabled, repeat the approved command when Docker Sandboxes is ready.
Gladsheim enables the VM if the room has no VM setting and B is still
ready. If you turned the VM off, run `gladsheim vm ROOM on` first.
If enabling the VM fails before the project test starts, the room pauses
and the pending test is cancelled. To continue without the test, inspect
the room and run `gladsheim resume ROOM` before repeating the command.

If a test stops after your independent `--view` answer was saved, a
manual restart would show the other agent your answer. Withdraw the
pending turn with `gladsheim pass JOB` and ask again in a new room.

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

## Hand over unfinished work

Tell your running session “let Codex finish this” or use the command
yourself. The checkout needs [work permission](assignments.md#enable-a-local-writer-and-a-separate-reviewer)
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

The [secret warning](sources.md#limit-what-you-share) covers the task, scope,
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
Then preview [adoption](assignments.md#take-accepted-work-into-your-repository) with
`gladsheim adopt branch ROOM`. The output names the full command. If a usage
limit holds the assignment, it names the command that continues after the
reset. Nothing is accepted, adopted, pushed or
merged automatically.

## Seat a running agent session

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

### Check for a listener

**Is the session still there?** The terminal's “Waiting for its session”
means a seat has a pending turn. The terminal does not show whether anyone
is polling. Use `gladsheim show ROOM` and check `participants`. The
`session` flag says who holds the seat. The `listening` flag means a poll
arrived in the last five seconds. A one-shot `turn` stops polling when
it prints the job, so Mattermost may report a disconnect while the
session is composing its answer. Check for an answer before retrying.

### Report to the room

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

### Set up a Stop hook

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

## Address another participant

In a chat or brainstorm, participants can address each other in their
answers. A paragraph that starts with `@Name` is a note for that
participant: it stays in the history, asks for no answer and takes no turn. `@Name?` asks for
an answer and gives them a turn, shown as “Hugin to Munin”. Such turns are
limited per message from you, 2 by default, for the whole room. Set 0 to 8
with `gladsheim exchanges ROOM 0` or under `[l] Limits`. A question past
the limit or the turn budget stays in the answer and the room says that it got no turn. Your
next message opens new turns and never waits for a question nobody has
started. Checking a statement or recording a decision also closes unstarted
participant questions. A participant's question waits for the seat's earlier turns, even
when a running session holds the seat. A fresh client uses the last profile
that answered successfully for that seat in this room. If the start fails,
start the turn by hand.
A running session that takes the seat before the handoff answers it instead.
A watcher on `turn --follow` gets a `note` line for what others address
to its seat without a turn. It flags only the questions that got no turn
when the limit was reached. It reads each shared answer once, so a later
name change cannot redirect an old note. It keeps waiting while the engine
restarts. It announces a ready turn only while the room has time and turns
left. Extending an expired room can make the turn available again.
A seat also answers to the name of its last successful client. For example,
`@Codex` reaches seat B after Codex answers for it.
