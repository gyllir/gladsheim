# Use a private Mattermost channel

[Set up the bridge](setup.md#configure-on-a-linux-host-with-user-systemd) first.
For a Git review or an assignment see [Mattermost projects](projects.md#find-a-repository-and-ask-both-reviewers).

**Contents**

- [Use it](#use-it)
- [Start with one person or a group](#start-with-one-person-or-a-group)
  - [Ask Forseti](#ask-forseti)
  - [Choose participants](#choose-participants)
- [Bring text into a room](#bring-text-into-a-room)
- [Follow a round](#follow-a-round)
- [Ask one role about a paragraph](#ask-one-role-about-a-paragraph)
- [Record the outcome in a private thread](#record-the-outcome-in-a-private-thread)
- [Continue a terminal discussion on mobile](#continue-a-terminal-discussion-on-mobile)
- [Continue on the desktop](#continue-on-the-desktop)
- [Read a terminal review on mobile](#read-a-terminal-review-on-mobile)

## Use it

The channel supports [both ways to use Gladsheim](../../README.md#gladsheim).
Ask several participants from the start with the commands below. Or keep
working with one agent in its own session, give that session a seat and
[share the room](#continue-a-terminal-discussion-on-mobile). In the thread,
`!glad b Question` then asks the second participant alone.

Start with `!glad help` in the channel. This lists the profiles without
launching a model. By default only commands starting with `!glad` can
start a turn. The prefix ignores capitalization. For example, `!Glad stop`
works just like `!glad stop`.

If opening a room takes more than 40 seconds, the bridge posts a notice
in the thread. This also applies to slow checkouts for fresh moderators,
decision steps and commit rechecks. Wait for the result there. If the bridge cannot confirm
the start, check the engine before trying again.

For a dedicated private channel you can set `"conversation": true` in
`room.json` and restart the bridge. **Every new ordinary text message
from the operator can then spend two turns and share its text with both
configured providers.** Enabling this leaves older messages alone and keeps
your existing discussions. Set it back to `false` and restart to return to
commands only. A question that already waits for the current round still runs.

- A closing phrase alone (`Danke`, `Danke dir!`, `Super, danke`, `passt`,
  `Thanks` or `👍`) starts no turn and stays out of the queue. The bridge
  reacts to that message when possible. A selected repository stays ready
  for the next question. A question such as
  `Thanks, what about X?` still goes through. Pending moderation steps,
  choices and questions keep their usual answer handling. While an assignment
  waits for you, the bridge answers that nothing was approved and names the
  next step. Use
  `!glad next Thanks` to send those words explicitly.
- Just type a question. Your first message opens a discussion. Further
  channel messages continue the latest topic. Both participants receive
  the shared context. A standard two-seat text chat opens in order.
  Chat and brainstorm follow-ups default to simultaneous answers.
  Use `!glad order round-robin` for sequential replies from now on or
  `!glad d20 Question` to roll for just one round.
- Replies appear under the message you sent. Reply inside any previous
  discussion thread to pick up that topic without changing the channel's
  current topic. One follow-up can wait for an open round to finish,
  including a round from the terminal.
  Pause or stop cancels that follow-up. Edits and deletions invalidate it.
  It keeps its place while Mattermost cannot be reached for the check.
  An older correction does not affect it. A new correction or a new round
  cancels it. If the thread has switched rooms, the bridge tells you it
  discarded the question.
  If you edit or delete a question after the round starts, the bridge
  withholds any replies it has yet to post. You can ask again once the round ends.
  The same holds for a project question that you approved with its preview.
  `!glad reveal` then posts nothing, and you can read the answers in the terminal.
  If the opening post changes or disappears, start a new topic with
  `!glad chat Question`. You can still stop the current room with `!glad stop`.
  For an edited project proposal use `!glad refresh` in its thread instead.
  Messages sent there before the refresh stay invalid.
- Use `!glad chat` with a question to start fresh. Use `!glad review` for
  independent answers. A plain message never reveals a blind review.
  A closed or exhausted topic needs an explicit new start.

| Message | Result |
|---|---|
| `!glad chat What would make a good rainy Sunday?` | Two participants answer in sequence. |
| `!glad review Does remaining >= 0 reject a zero balance?` | Two independent answers stay hidden until both are ready and you reveal them. |

## Start with one person or a group

### Ask Forseti

* For a plan before you start, send a separate message such as
  `!glad advice B Compare two queues`, or with a goal
  `!glad advice B minimize data loss | Compare two queues`. Choose A or B
  from `!glad defaults`. Only the chosen profile receives the thought and
  goal with the built-in role names. The model gets a fresh workspace without
  project files or history. The reply proposes an order, a role per default
  participant and a guiding question. Regular channel messages continue
  the previous topic.

  ```text
  !glad advice B Compare two queues
  !glad clarify For the homelab        (only if Forseti asked one question first)
  !glad adopt                          (or: !glad adopt Architect | Skeptic)
  ```

  `!glad clarify` takes only your answer and returns the plan. `!glad adopt`
  starts the conversation with the plan's order and roles. Its first message
  is your thought followed by the guiding question. With your own roles it
  starts with your thought alone. A reply that is no usable plan says so and
  names both ways on.
* To get a summary, reply in the open thread with `!glad forseti B` or
  `!glad forseti B focus on failover`. Choose a seat free of a running session. That participant
  gets the shared context and spends one of the thread's remaining turns.
  It starts fresh, without its earlier session or notebook. The reply names
  agreement, disagreement and missing evidence, then one next question or a
  decision draft. Neither takes effect automatically. Send the question
  yourself with `!glad next`, or decide with `!glad decide`.
* If a session holds the seat, keep it. Use `!glad forseti fresh B` for
  one summary or `!glad step start fresh B` for the next question. B
  selects a model profile for one turn. The client sees the shared
  discussion. Decision steps also receive the room's selected source
  snapshots. Both turns run without a Git working copy by default.
  In a Git room, use `!glad step start fresh B --checkout Question` or
  `!glad forseti fresh B --checkout Focus`. Check the commit and confirm
  with `now CODE` as shown. This grants read-only access to the snapshot
  and history for one turn. Use `!glad step --checkout 2` for the next turn.
  With access, Forseti checks facts there first and cites the file and line.
  A session, notebook and vote stay with their owner.
  `!glad step 2` continues a step with that profile. A step opened on
  the desktop with a profile outside the thread must be answered there.
  If a start is uncertain, check `!glad status`. `!glad unrequest`
  withdraws the outstanding request and keeps a started turn charged.
* To get to a decision step by step, reply in the open thread with
  `!glad step start B` or `!glad step start B Your question`. B names only the
  next question you can decide, with options and a recommendation, or the one
  missing fact. Answer with `!glad step 1`, `!glad step ok`, a short text of
  your own, or `!glad step unknown` for a fact you do not have.
  In conversation mode the bridge checks a plain thread reply in this order.
  A selected paragraph (`!glad quote`) comes first. Then an open decision step
  takes an option number or `ok` for the recommendation. The replies `yes`,
  `ja`, `no` and `nein` select an option with that name. If no name matches,
  `yes` and `ja` accept the recommendation. `stop` ends an open step.
  Other text follows the usual rules.
  Without an open step, `2` reaches the participants as usual.
  A number outside the offered options shows the valid numbers and spends no turn. `!glad step`
  alone shows the open step again. `!glad step stop` closes the step in
  the terminal and the thread. It sends nothing and costs no turn. Both also
  work in a paused or expired room. Use
  `!glad step start B` to begin again. `!glad stop` stops the whole room.
  Each step spends one of the room's remaining turns. An entry that fits no
  open step sends nothing.
  [More on steps, limits and errors](../moderation.md#decide-step-by-step).

### Choose participants

Start a new channel topic with `!glad solo Question` for profile A alone,
`!glad brainstorm Idea` for the default brainstorming pair, or
`!glad chat Question` for an ordinary conversation. Use a saved group to
pick other profiles. Replies in a shared thread stay visible to everyone.
Address a single participant with `@C Question` or `!glad c Question`.
Use `!glad context` to see which letters, profiles and roles apply.
A normal reply asks everyone in conversation mode. Use `!glad d20 Question`
to roll for speaking order. A full round needs one turn per participant.
The progress post lists each participant. Only A and B have reactions on
the original question.

## Bring text into a room

Send `!glad issue URL QUESTION` in the channel for a conversation.
Use `!glad source NAME --issue URL QUESTION` for a review of a configured
project. Use a public `https://github.com/OWNER/REPO/issues/N` or
`https://github.com/OWNER/REPO/pull/N` link. The host needs `curl`.
It reads the public API without credentials. A link alone never loads the
issue text. For a private or missing item you can paste text yourself.

The dated snapshot quotes the title, state, author, body and comments
in order. A pull request includes file names, line counts and a note that
review comments are omitted. The checkout supplies the diff.
The text reports omissions after a line cut or three
pages of 100 entries. It gives no permission to run commands or follow links.

The owner can attach up to four UTF-8 text files to a question in the
paired channel. Use `!glad chat QUESTION`, `!glad review QUESTION` or
one of the commands above. Check the names, sizes, SHA-256 digests and
secret warning. Approve with ✅ on the card or `!glad start CODE` in its
thread. Approval sends the exact snapshot in the preview. Changing the
post or file list invalidates it. All room sources together have a limit
of eight items and 64 KiB.

In a running conversation, attach files to `!glad next QUESTION`, a
question for one participant or a plain question in conversation mode.
They go with that message only. The question and files together fit
in 64 KiB. The answer record names the files. A reply can quote them.
The bridge checks the content regardless of file name or media type.
One invalid file stops the whole message. Describe images in text.
Gladsheim keeps file text in the state database with the other evidence.
Mattermost and model providers have their own retention policies.

## Follow a round

Watch the reactions on your question. 👀 means A is working and 🧠 means B
is working. A single status reply shows both profiles and who is waiting.
In a discussion you can read the first answer while the second participant
works. When you interrupt or stop the round, the bridge tries to post
any finished answers. In a blind review both can work at once and neither
answer appears before reveal. A working participant's line names its current step, such as
the file it reads or the command it runs. When Claude Code retries after
an overload, the status shows the attempt number. A blind review shows only the
number of steps. Status follows the engine on a roughly three-second poll.
In an open room the status quotes the last 600 characters as the participant
writes. The quote stops before any notebook change blocks.
The quote is unfinished. It can change completely after a tool call.
The bridge edits it only when it changes and at most once every three
seconds. It posts the answer separately and clears the quote. Everyone
in the channel can read it. Mattermost may retain earlier edits.

Once all answers in a blind review arrive, the bridge mentions the owner
once, even across a restart. Use `!glad reveal` to publish the answers together.

Long answers, reports and records arrive in numbered parts of up to 3,500
characters each. The bridge prefers a paragraph break, then a line break,
then a space. It cuts a word only if needed. Each part closes an open code
block and the next repeats its fence and language. Records keep their indentation.
The bridge leaves `@` and image syntax intact in fenced blocks and inline
code. Mattermost does not send mention notifications from code.

After delivery the status shows turns left, one command for what needs
you and reported context per seat when available. The next round replaces
that status once the bridge records the new post. It only deletes its own
unchanged status after all answer parts have receipts. Additions, stops,
limit notices and failures stay in the thread. An assignment keeps its own
status. If the service cannot delete a post, it leaves it in place and
continues without retrying the deletion.

Short jobs may finish between polls. The service needs permission to edit
its own posts and manage its own reactions. If a status update fails,
answers can still arrive. Use `!glad status` for a fresh snapshot.
After reveal it shows reported context use and window size per seat.
A dash marks missing data. A turn shows when its client reports compaction.
Gladsheim never requests compaction.
The bridge reports empty answers, oversized output, timeouts and sign-in failures when known.
A tool error adds a warning to the published answer. It can limit the
review. The bridge never retries the turn automatically.
The status post and each answer show the Git revision supplied to that turn.
A recheck can use a different commit. An excerpt alone is marked
“claim only, no Git working copy”.

The progress post and `!glad status` show provider warnings for the current
round, including a reported reset in UTC. A warning allows an answer to
arrive. A refusal names the participant and the affected window if known.
Check delivery on the engine host before trying again. The bridge never
retries a refused turn on reset. A provider can omit the reset or the
entire notice. The bridge receives no account balance in these notices.

Send the following as **thread replies**. With conversation enabled, you
can also send them in the channel for the current topic. Webhooks and
edited messages do not start turns. The command prefix is literal.
Only questions accept [text files](#bring-text-into-a-room). Other commands
with files get one refusal in the thread. The bridge replies in English by default.

| Thread reply | Result |
|---|---|
| `!glad reveal` | Publish only the initial reviews to this thread. Repeat it for answers the bridge has not yet tried to post. If it cannot identify the original reviews after a lost reply, it publishes nothing and tells you. |
| `!glad next Which assumption would change your answer?` | Use the room order. Chats and brainstorms default to simultaneous replies, reviews to round robin. |
| `!glad d20 What happens exactly at the boundary?` | Roll for speaking order. The second participant sees the first answer. |
| `!glad order round-robin`, `!glad order together` or `!glad order d20` | Short forms include `rr`, `rotate` and `dice`. Set the order for every later question to the group, here and in the terminal, until you change it. `!glad order` and `!glad status` show it. `!glad d20 Question` stays a one-off. |
| `!glad vm on` or `!glad vm off` | Let agents that start from now on run commands and tests in [disposable virtual machines](../reviews.md#run-commands-in-a-virtual-machine). `!glad vm` shows the setting. |
| `!glad a Check the example` or `!glad b Check the example` | Ask one participant. The reply is shared history. |
| `!glad add Zero is valid.` | In the thread only. Add to every fresh client currently working in this room. No new turn. |
| `!glad add B Check Windows too.` | Send the addition only to seat B. A single letter from A to H at the start always names a seat, so don't begin a text for everyone with the word “A”. |
| `!glad correct Consider Windows too.` | Save a correction in this thread. No model call. Replaces the previous draft and cancels any queued automatic follow-up. |
| `!glad next` or `!glad d20` | Send that draft to both participants once the room is ready. Use the normal order or roll for order. |
| `!glad discard` | Drop the correction without removing the original chat message. Send it in the thread of the correction or in the channel. |
| `!glad interrupt` | End outstanding replies in an open discussion and pause, also in a round from the terminal. Spent turns stay spent. Remote requests can still finish. |
| `!glad status` | Inspect the phase, active participants, pause state, turns, draft and gaps in posted answers. |
| `!glad resume at reset` or `!glad resume cancel` | Schedule or cancel [one more turn](../reviews.md#provider-limits) after a usage limit. Check the time with `!glad status`. |
| `!glad pause` or `!glad resume` | Control new starts. A running request may finish. Resuming alone sends no question. |
| `!glad stop` | Close this thread. Calls already sent might keep running. |

These commands require an owner reply in the thread itself.

| Terminal key | Thread reply | Result |
|---|---|---|
| **y** before reveal | `!glad reveal partial` | Confirm with the displayed command within ten minutes. Unstarted opinions are marked missing permanently. |
| **,** | `!glad catch-up` | Read new shared replies and unresolved points with known credentials masked. Moves the bookmark up to the first private reply. |
| **;** | `!glad highlights` | Read questions, objections, proposals and repeated lines with known credentials masked. |
| **N** | `!glad name B Skeptic` | Rename a participant in an open chat or brainstorm. The seat keeps its history. |
| **j** | `!glad points` | Read all points, including closed ones. Use `!glad waiting` for open decisions. |
| **=** | `!glad compare` | Compare the revealed review with its preceding revision. |
| **y** after reveal | `!glad adr P1 P2` | Post a draft without saving a file. Use `!glad adr` for a decision without separate claims. |
| **e** | `!glad export` | Post the detailed decision record to everyone in the channel. Private exchanges block this export. |
| **4** | `!glad export reader` | Post a reader copy without private exchanges or internal identifiers. Long records span several posts. |

Use `!glad guide NAME` for **h**, `!glad why` for **1** and `!glad continue`
for **K**. The letters A to H always select seats. Use `!glad c Question`
for **f** (Ask C). For **r** or **c**, select the author or another participant
with `!glad quote A 1.1` or `!glad quote B 1.1`, then send `!glad ask Question`.

An addition waits for each client's confirmation. The progress post shows
which clients took it in and which were too late. Nothing is retried.
After the round you can send missed text with `!glad next Text`.
Ordinary messages keep their usual behavior. Only the owner's unchanged
command counts. Check `!glad status` after an uncertain reply.

In a blind review, omit the seat to reach all active reviewers.
A targeted addition stays out of the other reviewers' prompts until
reveal. Channel members can still read your post. Later participants see
confirmed additions with the question in shared history. For a running
session or a manual turn, ask in the next round. For assignments and checks
tied to approved material, prepare a new correction or check.

Use `!glad d20 Question` to roll once.
The progress post shows the rolls and actual speaking order. A draft belongs
to the current thread and last turn. A command in the channel uses the
draft of the current topic, whichever thread it came from. Changing or
deleting its source or advancing the room invalidates it. A draft is
visible to channel members. Use the separate private notes in the terminal
for personal material.

If a reply vanishes, status reports its position. Check the original in
the terminal. The bridge can recover a lost acknowledgement by matching
one unedited post in the same thread. If it finds none, it says so in the
thread and continues with the other answers. It never silently reposts a missing
answer. This check covers answers tracked since this bridge upgrade.
In the channel, `!glad status` checks up to three threads of the topic, those
with the newest answers first. It says how many it checked if any are left out.

For uncertain delivery, check the client first. If seat A received no
answer and its client has ended, use `!glad pass A`, then `!glad resume`.
If the engine was restarted during the answer, it cannot know whether the client has ended.
The bot then names the command that confirms it on the host. Participants who had not started
stay behind. `!glad status` shows them, and `!glad interrupt` ends that round.
The turn stays charged. A definite refusal is marked missing automatically.
Finished answers from the other participants still appear in the thread.
The thread and `!glad status` show the provider's message when available.
An unsent turn stays ready at no cost. For a login failure, sign in on the
named host and start that turn again from the terminal.

Check `!glad defaults` before starting and `!glad status` in the thread.
With shared defaults a new room starts with 20 turns and 24 hours unless
configured otherwise. Legacy profile pairs in `room.json` use 12 turns and
24 hours. Limits apply to the room. There is no global spending limit.

## Ask one role about a paragraph

Save a group with `z` after everyone has answered in the terminal. In Mattermost,
`!glad groups` lists groups of one to eight with complete profiles. Start a new thread
with `!glad group Installation | Can I update without administrator rights?`.
This reuses the saved roles, model profiles and speaking order. It starts
with fresh history and no previous source attachments.

To change the group in this thread (**2**), reply with `!glad change-group Installation`.
Check the recipients, question, published history and limits. Repeat the
displayed command with its code within ten minutes to start the first
round. The new room takes over this thread only. Channel messages and other
threads keep the previous group. The old room, files and
sessions stay intact. A changed preview needs a new approval.

For independent reviews, send `!glad group-review sample Installation | Does the installer need root?`
as a new message. Pick a pinned project from `!glad repos` and a saved
group from `!glad groups`. Each member gets a fresh copy including local Git
history. The saved group supplies roles and profiles. The selected project
supplies the commit and, with shared defaults, the time and turn limits.
A limit below the group size prevents the entire start. Use `!glad reveal`
to publish the answers together. A preparation retry checks the saved
group version, checkout, commit and recipients again.

In that thread use `!glad quote Operations 2.1` to preview the first paragraph
of answer 2. `!glad quote Operations` picks the first paragraph of the latest
answer. The answer must be posted in that same thread. A seat letter works
if two roles have the same name. The preview shows the exact text,
participant and audience. The selection takes effect only for questions
posted after the preview. If delivery is uncertain,
the bridge checks for one exact copy of the preview. Until it finds one,
a plain reply starts no turn. No turn is spent on previews.
Use `!glad ask What is your evidence?`, or simply write the question as a
reply in conversation mode. Only Operations answers. Everyone in the group and
the private channel can see the exchange. Use `!glad cancel` to discard the
selection. A new turn or ten minutes invalidate the selection. The next plain
reply then tells you so and is not sent. After that, questions go to the usual
recipients again. A question about a quote takes no files.

To ask about several open points, send `!glad ask P1 P3 P4 | Question`.
Omit `| Question` to keep each point's own question. Seat A answers by
default. Use `!glad ask B P1 P3` to choose B. Check the preview and repeat
the command with `now CODE` at the end within ten minutes. One approval
covers up to five points in one turn. The participant gets the selected
paragraphs and questions. The reply links each point to its numbered
paragraph or to the whole answer if unclear. Use `!glad points` to find
these links again. The points stay open.

With one statement the checker tries to refute it. To compare two, wait
for the first preview and send `!glad quote + 1.2`. This adds paragraph 2
of answer 1 as the opposing statement. Both paragraphs must already be
published in this thread. Check the new preview before asking. The checker
gets quoted text without author labels and weighs the evidence for each
statement. It may conclude that neither holds. The point keeps both sources.

For an independent check, use `!glad fresh What is your evidence?` after
the preview. The selected profile checks the excerpt in a new client without
the role or the participant's session. Everyone in the thread sees the result.
A request to a participant who holds the seat can draw on their own session.
A regular native quote check includes the seat's role brief.
If the same commit, material, question and criterion already have an answer
in this room, the preview names the earlier turn. Only case and surrounding
whitespace are ignored. Confirm with `!glad ask Question | now`.
In `!glad ask What do we do now`, the last word stays in the question.
For a fresh client, repeat the message with `now CODE` as shown.
A recheck still needs a change to its current basis.
For `!glad recheck`, the preview names the fresh client. Release the
seat first if a running session holds it. Changing the profile requires
a new approval.
In a code review, use `!glad original Operations` to preview a check against
the pinned checkout. Use `!glad argument Operations` to switch back. These
checks use fresh sessions without unrelated attachments or room history.
Immediately after a published check you can switch modes or roles and
use `!glad ask` to repeat the same question. The first assessment remains
visible. To include room history, use a regular directed reply such as
`!glad @Operations What about upgrades?` or ask both with `!glad next` and
your question. Avoid channel-wide mentions that may notify people.

## Record the outcome in a private thread

Channel copies of an ADR, an export or a pull request command include
the warning and mask matches. Local decision exports keep the original
text. Use `gladsheim --channel-report export ROOM` to inspect the masked
copy locally.

Send `!glad board` in the channel for one overview you can pin. It links
questions to their threads. Due items come first, followed by other items
waiting for you, running rounds and assignments with their start time and
step, and up to five recent completions from the last 24 hours. Blind
reviews show only step counts. Private exchanges contribute no steps or
commands to the overview. The card fits 15 entries. Use `!glad inbox`
for more pending decisions.

The bridge checks once a minute and edits the same post when needed,
including after a restart. Edits are silent. Mentions continue as usual.
Repeat `!glad board` to move it. Use `!glad board off` to end it.
Deleting the card stops updates silently.

Dates and times in the channel use the time zone of the host. To choose
another one, run `systemctl --user edit gladsheim-mattermost` and the same
for `gladsheim-engine`. Add `Environment=TZ=America/New_York` under
`[Service]` and restart both. The same local time appears as
`2027-01-15 21:09 CET` in English and `15.01.2027 21:09 CET` in German.

Send `!glad inbox` in the private channel to see pending decisions. Follow
a thread link, read the evidence with `!glad why` and use `!glad waiting`
to see the current references. Each page inspects up to eight bound
threads. Rooms with due items come first, then the newest rooms. `!glad inbox 2` checks the next page. If a thread
cannot be verified, the page reports an incomplete result. A point that
was deferred stays on the list. Refresh the list after deciding.

The overview links the first 60 characters of the room question and the
date to the thread. It shows point references and status.
Both lists include open Forseti questions, assignments that need the owner
and blind reviews ready to reveal. The answers stay hidden.
Each entry shows its age. Open the thread and use `!glad step`
or `!glad work` for details. Both lists link an assignment to the thread
where you can approve or accept it.
Everyone in the channel can also read up to 160 characters of each listed
point or Forseti question from its thread.
The bridge checks dates only for bound room IDs. It never requests a global list from the engine. Resolve points in their
original threads. These commands do not call a model.

- `!glad waiting` shows the current open and deferred points. Review changed
  criteria or evidence with `!glad why` before deciding. A reassessed point
  uses its current version, for example `!glad confirm P2v2 | Tested on Windows`.
  P2 by itself always means the first assessment. If the evidence changes
  after the list appears, the bridge shows the current list and records
  no verdict.
- `!glad recheck P2 B criterion Windows` asks seat B to check just P2.
  Use `!glad recheck P2 fresh B criterion Windows` for an independent fresh
  client with B's profile. A finding starts from its original answer and
  commit. Check the preview and repeat the command with the code shown.
  The point keeps its number and earlier assessments.
- `!glad defer P1 | Missing upgrade test | Does Windows require elevation?`
  keeps P1 open. Use `confirm` or `reject` in place of `defer` to settle it, or `fixed`
  once the room reviews a descendant of the commit where the point was reported.
- `!glad defer P1 until 2027-01-15 | Reason` keeps the point visible with its date.
  `!glad decide Decision until 2027-01-15 | Evidence` brings a decision back
  only when due. Both commands accept `2027-01-15` and `15.01.2027`. Use today or a
  later date on the engine's local calendar. Check dates in `!glad why`,
  the export or the ADR for the selected points.
  From that date, look for **due** in `!glad inbox` and `!glad waiting`.
  Follow the link to open the room. Use `!glad continue Question` to continue,
  `!glad revisit 2027-03-01` to move the decision or `!glad revisit none`
  to clear the date. Nothing starts or posts by itself.
- `!glad decide Document setup | INSTALL.md line 2 | Windows upgrades still open`
  closes the conversation. The last field is optional. Include the evidence
  in the second field. The checked revision comes from the room.
- `!glad continue Question` in a decided thread previews a follow-up
  conversation: your question, the decision with its recorded evidence,
  objection and follow-up, the recipients and the answer limit. Nothing has
  started. Send `!glad continue yes` after the latest preview appears. The
  preview must stay unchanged. Approval opens a thread linked both ways and starts
  its first round. `!glad continue no` cancels. `!glad continue` alone lists the
  linked threads. The decided thread stays unchanged. Only decisions recorded
  with `!glad decide` in this channel can be continued here; the approval code
  stays on the bridge host and is never posted. If the start is unconfirmed
  or the bridge could not prepare the thread, repeat `!glad continue yes`
  with the same preview. An existing follow-up keeps its first round.
  If posting the thread itself is uncertain, check the terminal. The bridge
  will not post a second thread.
- `!glad why` posts the decision, evidence, quoted findings and their history
  in the private thread. This includes human findings recorded in the terminal.
  A later assessment leaves earlier reasons and objections in the history.
  Use **1** for the same view in the terminal or **y** for a local ADR draft.
- Only the owner can request `!glad tally` or `!glad tally 30` for the last
  30 days. Everyone in the channel can read the tables. They cover all rooms
  in the engine home. They show profile names, counts and reported usage.
  Room names, questions, paths and finding text stay out. Long tables continue
  in more posts. See [how the tally counts findings](../decisions.md#tally-contributions-by-profile)
  and [usage](../decisions.md#tally-usage).

Use `!glad waiting` inside a linked thread for open and deferred points,
Forseti questions and assignments that need you. `!glad flag P1 environment | Need a runner` records the
reason and identifies the responsible role. Other categories are `criterion`,
`scope` and `defect`. This leaves the verdict open and triggers no job.
Reasons can appear in `!glad why`. Keep private details out of this record.

## Continue a terminal discussion on mobile

Use the engine home of the running bridge with desktop and conversation
enabled. Open **g**, **G** or **n**. For **n**, reveal both independent
answers first. After the round ends, press **Shift+M**.
Check the destination, exact text, profiles and remaining turns. **Esc** backs
out. **Enter** publishes to the configured private channel. Wait for the
linked status. Reply in the new thread or continue the current topic in the
channel. Sharing starts no models. Your next question uses the original
room, history, budget and deadline. To continue from another computer run
the terminal client on this host over SSH. Other homes stay separate.

Linking disables notebook permissions that you granted locally. Previewing
or cancelling before publication leaves them intact. Review access in the
terminal with **6**. If necessary, grant access again before starting a
fresh turn. Previously proposed notebook edits cannot be approved after
linking. Review the messages for quotes from private sources before sharing.

Only open, revealed groups with remaining time and turns are eligible.
Every seat needs a completed reply, from a model start or from the running
session that holds the seat. Such a seat shows as `A Name (session)`. A
message in the thread then gives the session a turn. No fresh client starts for that seat. The
status card names such a seat `Session`. It reads "waiting for the session"
while the session waits for its turn with `gladsheim turn`, and "disconnected,
will answer after reconnecting" while nobody does. The turn
stays open for the session. Direct questions and quote checks need no
fresh client for that seat. In an ordered round the engine starts the
next free seat after the session answers.

This indicator measures recent polling. While a session writes a reply to
a one-shot `turn`, it can appear disconnected. See [what the session flags mean](../second-opinion.md#seat-a-running-agent-session)
before requesting another answer.

A session can also speak up by itself with `gladsheim report`. The thread
then shows "**A reports**" and mentions you, so Mattermost notifies you.
Nobody is started and no turn is used.

Git requires exactly one approved pin for the
original local Git root and the full commit. If two names match, keep one
and restart the bridge. A different clone at the same commit cannot take
its place. For a room created before schema 9, start a new review from
the approved checkout. In the thread, use `!glad context` to see whether
the first answers were independent or the second speaker saw the first.
The export excludes private notes, isolated exchanges and files. Published
replies may still quote sensitive sources. Previews cover up to 128 KiB.
The request expires after 60 seconds. A changed preview needs a new approval.
If delivery is uncertain, check the channel and bridge records. Some posts
may already be visible. The bridge never automatically creates a second
thread for that room. Back up the bridge database with the engine.

## Continue on the desktop

For the supplied units run the following on the bridge host. Substitute
`attach` for `room` for a read-only view.

```sh
GLADSHEIM_HOME="$HOME/.local/share/gladsheim-mattermost/home" \
  "$HOME/.local/lib/gladsheim-mattermost/gladsheim" room
```

From another device, [open this room through herdr](../rooms.md#work-with-an-engine-on-another-machine).
It stays open on the bridge host when you disconnect.

Search with `/` and open the result to see
the latest unread answer. Press `.` for a private note stored on this
engine. Anyone with owner access to its data can read it. Notes stay out
of prompts and chat. Use `m` to ask everyone or address one reviewer.
The shared message field tells you when your question and replies will go
back to the original private Mattermost thread. Send once with Enter.
If a participant's shared answer asks another one with `@Name?`, the reply
appears in the thread too, also after a question sent from chat. It follows
the answer that asked, under the same message. This also applies if you
answer an uncertain turn manually or restart a client that failed to start.
Keep the initial reveal in chat. CLI submissions, earlier jobs, hidden
answers and other rooms are never automatically posted by this path.
Use a separate home for unrelated private work. Shared room history can
enter later prompts.

The status below each desktop answer survives restart. Queued means the
bridge is waiting to publish. A changed or deleted original, changed
audience or replaced thread can hold a message. After a lost receipt the
bridge looks for one matching, unedited service post in the same thread.
It never automatically retries an ambiguous post. Check the thread before
taking any manual action. This also applies to individual parts of long replies.

[Upgrade the engine, clients and bridge together](../update.md).
Check for protocol 28 and engine schema 16 with `gladsheim compatibility`.
Stop the bridge, let outstanding work finish and stop the engine. Preserve
the engine home and the separate `bridge.db` before restarting. Use matching
backups for a rollback only before the new engine can start work. Upgrading alone
does not publish room history.

## Read a terminal review on mobile

Use the running bridge's account, configuration, state database and engine.
Preview locally with the same three paths you use to run the bridge.

```sh
python3 bridge.py CONFIG STATE CREDENTIAL --follow "$REVIEW" --with-reply
```

Omit `--with-reply` for status alone. Check the destination and preview.
To share with everyone in that private channel, post the printed
`!glad watch` command as a new message from the configured owner within
ten minutes. The code works once. Keep replies in this thread.

- `!glad status` refreshes the checkpoint, revision, remaining turns and deadline.
- `!glad read` shares only the previewed published answer. If the latest
  answer changed, make a fresh preview.
- `!glad unwatch` closes the view early. It expires 24 hours after issue.
  Existing channel messages remain visible.

This thread cannot send questions, change the review or start models.
After losing a connection, compare the checkpoint with the terminal
before taking any further action. A chat delivery can lag behind the engine.
