# Work in a local room

After building, open `gladsheim room` from a terminal. It starts a
manual engine if needed. Use `gladsheim attach` for a read-only viewer.

For a first run see [installation](install.md). For a running session
see [second opinions and seats](second-opinion.md).

**Contents**

- [Start the engine](#start-the-engine)
- [Find actions and pending decisions](#find-actions-and-pending-decisions)
- [Search, archive or delete a room](#search-archive-or-delete-a-room)
- [Choose a starting point](#choose-a-starting-point)
- [Choose the conversation](#choose-the-conversation)
  - [Choose a repository](#choose-a-repository)
- [Send a message](#send-a-message)
- [Write in a conversation](#write-in-a-conversation)
- [Add to a running turn](#add-to-a-running-turn)
- [Leave, return or extend](#leave-return-or-extend)
- [Return to a conversation](#return-to-a-conversation)
- [CLI equivalents](#cli-equivalents)
- [Switch between the terminal and Mattermost](#switch-between-the-terminal-and-mattermost)
- [Work with an engine on another machine](#work-with-an-engine-on-another-machine)
- [How the room connects participants](#how-the-room-connects-participants)

## Start the engine

To work with signed-in local reviewers, run the following from the root
of the source checkout after building. Check your account terms and use trusted
test inputs. The engine runs as your OS user and can use local CLI sessions.

```sh
export PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH"
gladsheim room --enable-native
```

The header shows the connected engine's mode and, at the right, the build
of this window, for example `0.1.0-alpha.1 dd15387`. A `+` marks a build from
uncommitted changes. A narrow header shows only the commit. If the engine
is another build, the header names both. `gladsheim --version` and `!glad status` print the same stamp. A running engine keeps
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

## Find actions and pending decisions

| I want to… | In the room |
|---|---|
| Start with the same people and settings | [**z** Groups](reviews.md#reuse-a-group) |
| Check which replies the models will see | [**F6** Context](sources.md#limit-what-you-share) |
| Ask the whole group | [**m** Room order or **w** Roll D20](reviews.md#move-from-review-to-discussion) |
| Check one paragraph and come back to it | [**c** Cross-check, then **j** Points](decisions.md#revisit-a-single-claim) |
| See decisions across rooms | **7** Waiting for me |
| Read new replies after a break | [**,** Catch up](#return-to-a-conversation) |
| Review changed evidence | [**=** Compare revisions](decisions.md#compare-evidence) |
| Save an open question without deciding | [**y** Draft ADR](decisions.md#draft-a-decision-from-selected-points) |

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
If a decision field is invalid, the form keeps your entries and moves the
cursor to the field to correct.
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

## Search, archive or delete a room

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
and unresolved deliveries. In a stopped room, use `gladsheim pass JOB` after
the client ends to close an uncertain delivery. Cancelled turns do not block
deletion. An answer that the Mattermost bridge has not posted yet is deleted too.
A Mattermost thread stays in Mattermost. A reply there starts nothing
and tells you the room was deleted. If it was the current topic, start a new one
with `!glad chat Question` or select a project with `!glad repos`.
`gladsheim delete ROOM` does the same without the confirmation. Both turn on SQLite's `secure_delete`
setting before removing the room's data. Backups keep their copies.
If the open room disappears, the terminal returns to the list. Select a
room before writing again.
Archiving hides the thread from the default picker and keeps its history.
It does not stop work. The original question stays intact. Use PgUp/PgDn to page,
Enter or a click to open, and Esc to return without changing the selection.
The sidebar shows up to seven nearby reviews. The picker loads summaries
when opened. Reopen it to refresh the results. In scripts, `gladsheim list`
returns the latest 50 reviews. Use `gladsheim browse` and pass the returned
`next` cursor to `gladsheim browse --before CURSOR` until it is null.

## Choose a starting point

Set `notifications = true` at the top of `config.toml` to watch the rooms
listed by the terminal. It alerts you when a turn or round finishes, a
running session [reports](second-opinion.md#seat-a-running-agent-session), an assignment
becomes complete, held or uncertain, or a decision or answer needs you.
Alerts give only the occasion and the number of rooms waiting for you.
Opening a room clears it from that count. Existing activity is quiet at
startup. The displayed room alerts only for finished native replies,
reports and a client that ended without an answer. The terminal uses notify-send on Linux, Notification Center on macOS and a taskbar alert on Windows.
Over SSH it rings the terminal bell instead.

While a started client works, the room shows its current step, such as the
file it reads or the command it runs, and how long nothing was heard.
When Claude Code retries after an overload, the turn stays active and the
step shows the attempt number. In a blind review only the number of steps
and that time appear. The step is a sign of life. Gladsheim does not store
it. A linked Mattermost thread shows it in its status post.

In an open room you can read an **Unfinished** answer under the seat as
Claude or Codex writes. The terminal shows up to six wrapped rows. Press
Esc to leave the input field, then **v** to read more. Scroll up to hold
your place. **End** follows the latest text.

The engine keeps the last 4,000 characters in memory until the turn ends.
A new text block replaces an earlier remark. The preview stops at the
first line starting with `NOTE-CHANGE-`. Only the final answer enters
history, prompts, points and exports. `gladsheim show ROOM` includes the
unfinished text in `progress.partial` when the step is visible. Blind
reviews keep both hidden. `wait` keeps its completion report. `second`
and `delegate` print steps without the unfinished text.

In a linked Mattermost thread the current status shows a short extract.
The bridge splits long answers, reports and records into numbered posts.
It prefers paragraph breaks and repeats code fences across posts.
After delivery the status shows turns left, the next owner action and reported
context. See [what stays in the thread](mattermost/use.md#follow-a-round).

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
working directories under your own account. See [Codex file access](reviews.md#codex-file-access).

## Choose the conversation

Use the CLI or terminal room locally. The only chat integration is the
[private Mattermost pilot](../integrations/mattermost/README.md).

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

See [how to switch clients and where they differ](development/surface-parity.md).

### Choose a repository

No clone yet? A [public snapshot](mattermost/projects.md#download-a-public-commit-on-first-use)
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
**Ctrl+P**. You can paste a single line into any repository field.
No thread or draft is needed. The picker behind **n** or
**Shift+G** offers the same under **Manage repositories**, as does **F8** in
the question or repository field of a draft. The [repository guide](development/surface-parity.md#updating-code-and-integrating-work)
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

See [sources and notes](sources.md) to attach a passage or limit shared history.

## Send a message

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
  account access. See the [client checks](development/verification-mattermost.md#two-roles-with-one-model).
  Use **Tab** to edit any option and Enter
  to return to the message. **Ctrl-U** clears the current field.
- Paste multiple lines into the message or insert a line with **Ctrl-N**.
  **Esc** keeps a message draft in this session. **Ctrl-D** discards it.
  **F1** shows the shortcuts inside the editor. After Esc or a failed send, reopen
  the same action in this thread to recover its text while the room stays
  open. If the conversation has not advanced, the selected options and room
  setup also return. If a message was saved but a start failed, inspect the pending turns.
  For independent checks, moderators and decision steps, **Esc** at
  confirmation returns to the filled form. For Git access, enter `yes`
  or `no` in any case. A blank field leaves access off.
  Use **s** and **F5** for an explicit start of a pending job. If the
  second speaker in an ordered round already has an approved profile,
  start just the first speaker. The second keeps the original approval.
  You can also start a pending participant question or pass it with **k**
  before recording a decision. A fresh
  session for a shared follow-up receives the selected published history.
  VM turns and follow-ups to multi-point checks require a fresh session.
- Explicit edits take priority. Follow-ups prefer the current thread's
  profiles. Passing a turn keeps the previous profile. Saved brainstorms
  retain their participant count. For a new thread, configured profiles
  take priority over the last successful selection in this home. Use `gladsheim last-profiles`
  to see that selection. New threads start fresh sessions.

## Write in a conversation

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
[F6](sources.md#limit-what-you-share). **Esc** keeps the edited text in the input
field. If the draft changes the room settings or profiles, **Enter** opens
the form again so you can review them before sending. **Ctrl-D** in the
form discards the draft in both places. On Windows 11, and with
`GLADSHEIM_UNFRAMED_INPUT=1`, **Enter** opens that form and **F2** sends,
because a pasted line ending arrives there as Enter. The form preserves
the break when more text follows. In this mode a Tab in the inline input
inserts four spaces. Use **Esc** for commands. If the engine stops while
a room is open, the window says so, tries again every second and keeps
what you typed. **Shift+N** saves all names at once, so you can swap two
names. Use distinct names of up to 24 characters. Avoid `all`, another
participant's seat letter and trailing colons or commas. Names replace
the seat letters in the history and work in `@name`. If the participant you
address is renamed in another window while the form is open, you are asked
to check the recipient before anything is sent. A rename in the very
moment of sending can go unnoticed. The text then goes to the seat that was
shown.

Set `GLADSHEIM_ROOM_INPUT=commands` to open conversations with the command keys
active. Reviews are unchanged: **m** opens the form and keeps the speaking order.

## Add to a running turn

While a fresh client is working, press **+** and type the addition.
**F5** sends it to every fresh client working in this room. Use **Tab**
to enter one seat first if only that participant needs it, or start the
text with `@name`. If nobody or several have that name, the form stays open
until you enter a seat or start with `@all`. The form shows who gets the
text while you type. `@Claude` and `@Codex` mean the client that is working
now, otherwise the one that answered last. In a blind review, leave the
seat blank to keep all active reviewers equally informed.
A participant who has yet to start gets no live addition.

```sh
gladsheim add ROOM "Zero is a valid input."
gladsheim add ROOM "Check the empty list too." --seat B
```

This opens no turn and costs no turn. Each turn shows **waiting** until
the client confirms **taken in** or the addition is **too late**. Nothing
is sent again by itself. You can write to others or send further additions
in the meantime.

The terminal keeps late text as its own draft for the participants who
missed it, apart from the message you are writing. After the round, press
**Esc** then **m**. The form names the recipient, also while you edit the
address, and sends only when you confirm. A draft for everyone can go to
one participant instead: start it with `@name`, for example when only one
turn is left. If several drafts wait, a list shows each with its recipient
in the order you sent them, and your own message last. **Esc** keeps a
draft and **Ctrl-D** discards it. **Enter** in the input field sends only
the message shown there.

In the Mattermost thread use `!glad add Text` or `!glad add B Text`.

The room, history, export and `why` show the status per turn. In a blind
review the text stays hidden until reveal. Later participants who read a
turn in the shared history also get its confirmed additions. Running
sessions and manual turns cannot take live additions. Ask in the next
round. For an assignment or a check tied to approved material, prepare
a new correction or check with the updated text.

To save a correction for the next round without sending it, press **+**
and use **Enter** in the message field (**F2** on Windows). This keeps
a local draft even if a reply arrives while you type. With a seat, the draft
stays addressed to that participant. If the input field holds another
message, that message stays and the correction waits as its own draft.
If the room closes first, the terminal shows all its unsent texts once for copying.
Leaving the terminal discards the drafts. **p** pauses new starts and lets
the active reply finish.

In an open discussion **x** interrupts the current round after confirmation.
Outstanding replies become missing. A turn no client has claimed yet returns
to the budget. Other spent turns stay spent. Late answers are rejected.
Resume with **u** and send the correction. An unknown local worker blocks a
resume. A remote provider may continue billing an interrupted turn.

## Leave, return or extend

The room defaults to 20 turns and 24 hours. Each started answer uses
one turn, including uncertain deliveries. A fresh client stops at the room
or assignment deadline. It also times out after 30 minutes without an event.
Each event resets that timer. **l** adds turns or hours to an idle,
unfinished room, even after expiry. This never starts a model.
Limits are 100 remaining turns and 30 days ahead.
The form saves all limits together. If any value fails, all limits stay as they were.
**p** pauses new starts and **u** resumes. Work in progress may finish.
After a [usage limit](reviews.md#provider-limits), **U** schedules one
more turn at reset or cancels it. Pausing also cancels it.

Press **q** then **k** to keep an active thread and leave. **b** returns to
the room, **p** pauses and leaves, and **x** stops the thread after you type
`stop`. The engine stays running. Use the same home to return and **/** to
find your thread. Set `GLADSHEIM_ROOM_EXIT=detach` to leave immediately
and preserve state.

## Return to a conversation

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

## CLI equivalents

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

## Switch between the terminal and Mattermost

The bridge posts in English by default. Set `"language": "de"` in
[`room.json`](mattermost/setup.md#connect-one-private-channel)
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

[Continue a thread on the desktop](mattermost/use.md#continue-on-the-desktop)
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

## Work with an engine on another machine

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

A session on your own device can [ask for a second opinion](second-opinion.md#call-in-a-second-opinion-while-you-work)
through the same host. The question travels on stdin, so no shell reads it.

```sh
printf %s "$Q" | ssh HOST gladsheim second - --client codex
printf %s "$Q" | ssh HOST gladsheim second - --client codex --approve CODE
```

`--repo` then names a checkout on the host. Commit and push first if the
answer depends on your latest work, and update that checkout.

## How the room connects participants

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
