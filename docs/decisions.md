# Points and decisions

After [reveal](reviews.md#move-from-review-to-discussion), inspect findings and
evidence, record a decision and choose what to share with a reader.

**Contents**

- [Revisit a single claim](#revisit-a-single-claim)
- [Revisit the evidence](#revisit-the-evidence)
- [Draft a decision from selected points](#draft-a-decision-from-selected-points)
- [Compare evidence](#compare-evidence)
- [Give a reader the decision](#give-a-reader-the-decision)
- [Continue from a decision](#continue-from-a-decision)
- [Tally contributions by profile](#tally-contributions-by-profile)
- [Check reported usage](#check-reported-usage)
  - [Tally usage](#tally-usage)

## Revisit a single claim

After a cross-check, press **j**. Select the claim, then confirm, reject
or defer it with your evidence. The thread stays open.

To ask one participant about several open points, press **j**, select a
point and choose **Mark points to ask together**. Use **Space** to mark
up to five points. Press **Enter** and choose the participant. Leave the
question empty to keep each point's question. A shared question applies
to every selected paragraph. **Esc** in the preview returns to your question.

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
room revision stays pinned. After an answered check on original code, the
export shows the commit of the quotation under `Source` and the checked
commit under `Current assessment`. The new assessment uses the excerpt, explicit
additional text and current role in a fresh session. The preview checks the
role instructions for likely secrets too. The question and
reply are visible in the local room. Leave private information out.
The local recheck does not post an update to a linked chat.

Only P2 reopens. P1 keeps its verdict. Use **Inspect source and replies**
to see earlier versions. The quotation keeps the commit it was written on.
A missing answer can be deferred. A decision that names the point then
records the last answered check and lists the unanswered one separately.
In `decide`, both `--source P2` and `--source p2` refer to point 2.
Resolving the point requires evidence. In the CLI preview with
`gladsheim recheck ID 2 --criterion Windows`. Repeat the command with
`--approve HASH` to queue a manual turn. For a fresh client, add
`--client provider:model:effort` to both commands. Put `--send-id ID`
before `recheck` on approval to start it immediately. Only that profile
can answer the turn. Release a running session's seat before a recheck.
Changing the assessment or profile invalidates approval. Unchanged
inputs return zero turns without an approval token.

For a check, recheck or fresh review, Gladsheim names the earlier turn
if this room already has an answer for the same commit, material, question
and criterion. Only case, surrounding whitespace and the order of two opposing
statements are ignored. Confirm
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
for everyone. Start it with `@name` to ask one participant, even with only
one turn left. Only the claim is copied into the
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
gets both statements as quoted data without author labels. Statement 1 is
the one you selected first, statement 2 the opposing one. Checks requested
with an earlier version keep the numbers they were sent with. It weighs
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
different input fails. For an unchanged GitHub issue or pull request, the retry
keeps the first snapshot time. Inspect the room after interrupted delivery.
Use `chat "Question" --member Analyst` for one participant, or repeat
`--member` up to eight times. Topic reviews use two. Git reviews default to two and support one to eight.

## Revisit the evidence

Press **1** in a thread with findings or a decision. The history includes
the reviewed commit, decision, evidence and earlier objections in order.
From the CLI use `gladsheim why ID`. In a linked private Mattermost thread
use `!glad why`. This posts the record to the thread. Both versions include
additions to shared turns only. Private notes stay local.

## Draft a decision from selected points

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

## Compare evidence

Press **=** after revealing a revised review, or run `gladsheim compare ID`.
Minus marks earlier text, plus marks current text. Points carried to the
new revision retain their sources. An unrelated P1 is never matched by
number alone. For two separately recorded human decisions on the exact
same question, use `gladsheim compare NEW_ID --previous OLD_ID`.
Matching wording alone cannot establish that the projects are the same.
Check the room and revision identifiers before relying on the comparison.

## Give a reader the decision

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

## Continue from a decision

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
or with `--cancel`. After the room opened, `--cancel` only names it and how to
stop it. `gladsheim linked ROOM` lists the decision a room continues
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

## Tally contributions by profile

Run `gladsheim tally` for all turns in this home or `gladsheim tally --days 30`
for the last 30 days. Add `--json` for the rows as data. The tally reads
existing records. It starts no clients and saves nothing.

Missing specifications and written rules have their own **Not checkable**
column. They stay out of all finding counts.

Each other revealed `FINDING` paragraph counts once for the profile that reported
it. A recheck or `revise` updates the verdict and keeps the original turn
time. Fixed findings also count as confirmed. Points marked by the owner
and points still under blind review stay out. Running sessions share a
findings-only row. Answers given after a session left its seat count as
yours. Alpha.4 and earlier did not record that a session left, so later
answers in those rooms still count for the session. Erasing a room removes
its contributions.

**Alone** counts confirmed findings in rooms with at least two participants.
Another profile reporting the same file at overlapping or adjacent lines
rules this out, even if its finding was rejected. **No location** counts
all findings without an explicit location. The tally accepts `path:line`,
`path:first-last`, `path:line:column` and `path#L41`. Findings without
a location never count as alone.
See [usage](#tally-usage) for the other columns.

## Check reported usage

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

### Tally usage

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
