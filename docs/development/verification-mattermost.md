# Mattermost and follow-up checks

These [verification records](verification.md) cover private threads,
desktop use, assignments, recovery and reading decisions.

Commit identifiers in this log name revisions of the private development
history before the public start. They do not exist in this repository.
The entries stay as a record of what was tested and when.

**Contents**

- [Private Mattermost bridge, December 17](#private-mattermost-bridge-december-17)
- [From a private Mattermost question to a desktop review and back](#from-a-private-mattermost-question-to-a-desktop-review-and-back)
- [Sharing a revealed Git review in either direction, 18 December 2026](#sharing-a-revealed-git-review-in-either-direction-18-december-2026)
- [Losing the engine response after both clients start, 18 December 2026](#losing-the-engine-response-after-both-clients-start-18-december-2026)
- [First question from a ZIP, 18 December 2026](#first-question-from-a-zip-18-december-2026)
- [Returning to a deferred installation question, 18 December 2026](#returning-to-a-deferred-installation-question-18-december-2026)
- [Two roles with one model](#two-roles-with-one-model)
- [Corrections during a turn](#corrections-during-a-turn)
- [A shared note and private first drafts](#a-shared-note-and-private-first-drafts)
- [Recover the same review from several clients](#recover-the-same-review-from-several-clients)
- [Checking an excerpt against a revision](#checking-an-excerpt-against-a-revision)
- [Independent turns and continuing a decision](#independent-turns-and-continuing-a-decision)
- [Forseti: opening plan and moderation turn](#forseti-opening-plan-and-moderation-turn)
- [Bringing a passage into a conversation](#bringing-a-passage-into-a-conversation)
- [Per-room notebook access](#per-room-notebook-access)
- [A delayed approval on a phone](#a-delayed-approval-on-a-phone)
- [Mobile round control and recovery](#mobile-round-control-and-recovery)
- [Assign work from an eight-person review](#assign-work-from-an-eight-person-review)
- [Reuse a group on a pinned Git project](#reuse-a-group-on-a-pinned-git-project)
- [Upgrade a discussion from protocol 10 to 12](#upgrade-a-discussion-from-protocol-10-to-12)
- [Pending decisions across private threads](#pending-decisions-across-private-threads)
- [Recovering the same progress receipt](#recovering-the-same-progress-receipt)
- [Leave after approving the implementation](#leave-after-approving-the-implementation)
- [Multiline input across consoles](#multiline-input-across-consoles)
- [A missing client in a long model list](#a-missing-client-in-a-long-model-list)
- [Recovering a receipt after removing a client](#recovering-a-receipt-after-removing-a-client)
- [Windows 11 account boundary](#windows-11-account-boundary)
- [What an independent reader receives](#what-an-independent-reader-receives)
- [Reopening a thread with several new answers](#reopening-a-thread-with-several-new-answers)

## Private Mattermost bridge, December 17

The [one-owner pilot](../../integrations/mattermost/README.md) was exercised
from a separate Linux host against a live Mattermost service. With scripted
providers, two simultaneous threads survived a bridge restart. A reveal in
the wrong thread left the review hidden. A repeat reveal did not republish.
Ordinary text did not start a turn. Stop prevented a new round.

A separate live run in a private test channel used two synthetic proposals
and six native responses from Claude Sonnet and Codex gpt-6.3-astra at low
effort. Both initial answers stayed hidden in the viewer until reveal.
The first review exposed a generic title in the TUI. After the fix the
second review displayed the submitted question. Pause through owner TUI
was visible in the thread and prevented reveal. Resume and reveal in
Mattermost exposed both answers in the viewer. An ordered D20 follow-up
used two more turns in the second room. No unrelated marker was observed.
This tested personal text discussions. It did not test arbitrary users,
team permissions, repository input or automatic publication of TUI edits.

With delayed scripted providers in the live test channel, both reactions
appeared during a blind review and cleared as each job completed. Neither
answer appeared before reveal. In a second thread the reaction switched
from A to B and the first answer appeared before B finished. Stopping an
active review cleared both reactions. Offline tests also cover B speaking
first, two identical profiles and repeated polling after the first answer.

In opt-in conversation mode a plain channel message opened a topic. A
plain follow-up during the first round waited and received both initial
answers as context. After opening a separate topic, a reply in the older
thread and another plain channel message left six and eight turns in
their respective topics. These checks used live Mattermost and scripted
providers. Offline checks cover switching from commands, skipping old
posts, resuming a queued question after restart, edits and cancellation.

## From a private Mattermost question to a desktop review and back

On 17 December 2026 the Linux build at `6c270ce` completed two isolated
runs on a remote engine. The first drove the real Mattermost API. The second
used the deployed Mattermost web UI in Chromium with a 412 × 839 mobile
viewport and touch emulation. Both used a real terminal and signed-in CLI
clients. Physical phones, native mobile apps and independent users remain
untested.

The synthetic project at `010ddd357fa4a53d6009a92e88ca84f4edd4ddac`
contained one four-line file, INSTALL.md. It described copying the client
into a user directory and installing an optional privileged service.
There was no evidence for Windows upgrades.

| Step | Observed result |
|---|---|
| Start in chat with `!glad source demo` and ask whether installation needs admin rights | Preview showed question, revision, two profiles and limits. The first engine was still empty. |
| Reply `!glad start` to authorize sharing the project and question | Two separate worktrees at that commit. Claude Sonnet and Codex gpt-6.3-astra, both low effort, each started once. |
| Wait for both, then `!glad reveal` to publish the two independent answers | Both completed before reveal. No answer in the blind view. Each answer appeared once. |
| Open `room` on the engine host, use `c`, `]` and Enter on the first paragraph of B | The terminal showed the commit and participants. The question field identified the original Mattermost thread and preselected Claude. |
| Ask if the answer covers the optional service | Enter started Claude once. The original thread received one reply pointing to line 3. |
| In the same thread, send `!glad decide` with the standalone decision, lines 2 and 3 as evidence and the open Windows question | The stored record showed the original revision, quote, evidence and outstanding objection. The first run also checked the local ADR. |

Each history contained one creation, three reservations, three claims, three
starts, three completions, one reveal, one cross-check and one decision.
No model was invoked to record the decision. There were no IDs to copy, no
repeated profile, source or question fields and no repeated start prompts.
A premature reveal during the browser trial was refused without revealing
anything or starting another turn. The browser driver had matched text
outside the active thread. Scoping its readiness check to the reply pane
allowed the reveal once both reviewers had finished. A separate terminal
driver assertion initially expected seat letters where the native UI showed
provider names. Correcting that assertion required no model retry.

## Sharing a revealed Git review in either direction, 18 December 2026

Two isolated Linux trials used the changes through `ffd0e89`, real signed-in
Claude Sonnet and Codex gpt-6.3-astra clients, a private Mattermost test
channel and a terminal. The test driver sent the chat messages through the
API. Chromium displayed the resulting threads at 412 × 839 with touch
emulation. These were scripted runs. Physical phone operation and an
independent reader remain untested.

Both used the synthetic project at
`39aceacb7aaf1423f5d6beb897d6b203d056b4f6`. The question was whether
installing the client requires administrator rights.

* **From the thread.** The project preview showed the exact commit and
  profiles. A bare `!glad start` without the preview code created no room.
  Approving the current preview with ✅ authorized two separate checkouts.
  Both jobs finished before reveal. The two answers appeared once each
  after `!glad reveal`. In the terminal, selecting the first paragraph of
  B's answer and asking A about the optional service started only Claude.
  This question used an excerpt workspace. Its answer appeared once in
  the original thread. The decision there and the exported ADR preserved
  the revision, lines 2–3 of INSTALL.md and the open Windows upgrade question.
* **From the terminal.** Two different pins pointed at the same commit in
  separate clones. Choosing `demo` from outside a repository selected its
  low effort profiles instead of the home defaults. Two starts used two
  of seven turns. After reveal, a private note stayed out of the preview.
  Confirming the preview shared the two answers once each in a new thread.
  The posts contained no private marker. The header and `!glad context`
  identified `demo`, the full commit and two independent first answers.

The recorded histories contained three starts and three completions in
the first case and two of each in the second. Each had one reveal. No
room ID, question or profile needed to be copied between clients.
The temporary account was disabled and the test channel archived.

## Losing the engine response after both clients start, 18 December 2026

A third private Mattermost run used the synthetic installation question at
`c3f77743fea3d6760085558ba5989667f29149d1`. A wrapper around the bridge's
local CLI waited for both real clients to acknowledge their starts and then
discarded the successful engine response. The trace contained one submit
and one receipt lookup. The thread offered reveal and both answers appeared
once. Engine history showed one room, two reservations, two starts, two
completions and one reveal. Ten of twelve turns remained.

This checks a lost response while the bridge is running. It does not cover
a process crash. The core test `recover_only_a_confirmed_private_review`
also checks that uncertain jobs and changed requests stay blocked. The
pilot test `test_confirm_private_review` changes the source message during
lookup and checks that the thread keeps its previous conversation.

## First question from a ZIP, 18 December 2026

On NixOS the extracted binary reported both local clients signed in before
creating any state. A fresh engine answered a synthetic weekday question
with one real Claude Sonnet turn at low effort. The client check itself
started no model turns.

The automated terminal trial in `Pilot.test_zip_first_question` uses simulated
clients in a separate extracted ZIP to control login state. It covers a missing
Claude login, starting with Codex alone, refreshing after login while editing
a draft, project defaults and a broken profile. These are operator and
automated checks. An unassisted first-time reader trial is still outstanding.

## Returning to a deferred installation question, 18 December 2026

On NixOS the engine was restarted with 34 synthetic rooms, including a
single-answer chat, brainstorms, a discussion and two Git reviews at
different revisions. The quick search for "Install on Windows" found both
reviews. The second showed the old commit and the deferred installer point.
Esc after paging down preserved the query and second selection. Reopening
returned to line 37. Searching the decision evidence for "Windows packaging"
with F5 found only that room. No IDs, profiles or answers were copied and
no wrong threads opened. A separate points trial reopened the question for
the original reviewer without including the owner's private objection.

The terminal driver used one real Sonnet answer for the single-answer
chat and scripted review text. Pilot.test_second_visit repeats the flow
offline with a call counter. One start total, including restart and search.
Pilot.test_room_index additionally covers pagination across 65 threads.
This simulates a second visit by restarting immediately.

## Two roles with one model

On 18 December 2026 the terminal test used Architecture with color disabled,
set the first profile once and copied it with F8. Architect and Operations
appeared on the corresponding answers. Both answers were hidden until reveal.
The engine checked both executables before starting the pair. With the second
executable unavailable it launched neither and spent no turn. A listed model
is no guarantee of live access. A simulated provider rejection after a
successful local login check retained only a sign-in hint and an uncertain
delivery state. It did not retry.

| Host and client | Sign-in, read and requested effort | Hook, interruption, usage and continuation |
|---|---|---|
| NixOS, Claude Code 2.1.346 | Personal sign-in, Sonnet low, Read only | Two recorded sessions before reveal. Gjallarhorn allowed one read and blocked the other. Only the allowed reader returned the random marker. Usage reported. Both local interruption stages and a separate resume trial passed. |
| NixOS, Codex 0.177.3 | Personal sign-in, gpt-6.3-astra low, read-only sandbox | Synthetic PreToolUse refusal in a local Codex harness. Usage reported. Both local interruption stages and resume passed. |
| macOS, Codex 0.178.0 | Personal sign-in, gpt-6.3-astra low, read-only sandbox | Two recorded sessions before reveal. Both readers returned the marker. Local PreToolUse refusal with simulated inference. Usage reported. Both local interruption stages passed. |
| macOS, Claude Code 2.1.351 | Personal sign-in renewed after expiry, Sonnet low, Read only | Two recorded sessions before reveal. Gjallarhorn allowed one read and blocked the other. Only the allowed reader returned the marker. Usage reported. Both local interruption stages and a separate resume trial passed. |
| Windows 11 service account and Ubuntu 24.04 container | No signed-in native pair provisioned in these environments | No inference, native tool, hook, continuation, usage or interruption claims for them. |

One macOS Codex continuation failed after a successful initial answer.
The adapter now closes stdin at completion and allows up to two seconds
for a clean exit. The two-role trial including continuation passed on
retest. The original cause remains unconfirmed.

Both adapters run without interactive permission prompts. Gladsheim declines
interactive requests and never supplies an owner's approval. The fixture
exercises a Codex approval request. Interactive clarification and live
approval dialogs remain unsupported. A user can ask a follow-up after
reveal. Effort is the requested value. The backend's internal effort is
unknown. Missing numerical usage counters are unknown, including a response
containing an empty object.

Interruption trials stopped the isolated room during claim and after a start
acknowledgment. Each local worker ended, one turn stayed charged, and a
restart preserved uncertain delivery and rejected redelivery. Provider
cancellation is unknown. A distinct session ID is evidence of session
separation within the client. It cannot establish independent reasoning.

Reproduce with an authorized personal account and a disposable project.
Each command starts real jobs. The follow-up requests a previously read
random value absent from the follow-up prompt. The earlier UUID request
conflicted with the instruction to keep internal identifiers private.
The probe compares session identifiers across the restart. The marker alone
cannot rule out another file read.

~~~sh
python3 scripts/live-read.py --authorize-owner-test --pair --gjallarhorn /path/to/gjallarhorn
python3 scripts/live-read.py --authorize-owner-test --pair --codex-pair gpt-6.3-astra --follow-up
~~~

## Corrections during a turn

On NixOS and macOS the personal Claude Code and Codex accounts listed above
each ran two synthetic solo chats. The interruption probe used a fresh home
and a three-turn budget for each request. It asked for four fictional birds
without tools and polled trace for the current job. Stop once on claimed
(before the start receipt), then repeat in a fresh chat on started. In all
eight cases the worker finished locally, one turn stayed spent, and the
result was uncertain. After an engine restart, manual recovery reported
no automatic retry. Running the same job again was rejected. These checks
cannot determine provider billing or whether remote work continued.

The following offline tests control races that live timing cannot guarantee.

- Pilot.test_supplement_during_reply finishes the turn between typing and
  saving the draft. Check the completion warning, text, budget and actual
  process invocations before and after sending.
- Pilot.test_late_start_after_interrupt releases the start receipt after
  interrupt. The second participant never starts and no late reply counts.
- Pilot.test_pause_keeps_started_reply lets a running client finish, then
  checks that the next participant is still waiting for a separate start.
- Pilot.test_technical_reply_status distinguishes an empty answer, an expired
  deadline and a report of no findings for both adapters.
- Pilot.test_native_fixtures checks child cleanup with a file lock, restart
  with an unknown worker, duplicate starts and the manual recovery record.

## A shared note and private first drafts

Run the following only with the account owner's permission. Each invocation
starts two real turns in sequence, first Claude Code and then Codex.

~~~sh
python3 scripts/live-read.py --authorize-owner-test --blind-drafts --codex gpt-6.3-astra
python3 scripts/live-read.py --authorize-owner-test --blind-drafts --codex gpt-6.3-astra --system-temp
~~~

Both NixOS trials used separate checkouts at one revision per trial.
Both clients returned the committed file and the value in an attached
synthetic Markdown snapshot. The original, uncommitted file, pre-existing
directory and note were unchanged. After reveal, the first answer's
invented marker was absent from the recorded blind room views, prompts
and second answer. The engine was restarted between the two requests.

These observations cover the data Gladsheim supplies. A snapshot is not
a grant of access to a live vault. The probes do not establish separation
of operating system accounts, provider memory or external tools. A request
for stronger isolation failed before dispatch in Pilot.test_minimum_isolation.
Pilot.test_blind_source_recovery checks an unavailable note and removal
of an attachment without losing a review. Pilot.test_retire preserves
uncommitted work. The separate Mattermost wire test checks that neither
fixture answer is published before reveal.

## Recover the same review from several clients

`Pilot.test_one_progress_record` uses 34 contributions, the local v1
interface, the reviewer commands in the assigned checkout, a PTY and a
simulated Mattermost transport. It checks lost receipts, duplicate evidence,
stale turns, scope and reconnects. The job variable scopes cooperative
clients. Processes with the owner's local privileges remain trusted.

In a separate private Mattermost channel, a terminal review on Gungnir
with 34 scripted contributions was opened in Chromium with a mobile
viewport and touch emulation. The owner read the previewed evidence and
matched the checkpoint. A stop request in the read-only thread was
refused. After closing that view, the engine still showed an open review,
34 contributions and 16 remaining turns. No physical phone or independent
reader participated.

## Checking an excerpt against a revision

On NixOS a synthetic Git review asked Claude Sonnet (low) to evaluate
a quoted claim. It reported the missing evidence. Codex gpt-6.3-astra
(low) then received the same question and claim with the pinned checkout
and located the random marker in the file. Both answers remained visible.
This checks the supplied context for these two runs. It cannot establish
isolation of a host account.

`test_scoped_recheck`, `test_mobile_decision` and `test_mobile_group`
exercise paragraph selection, reusing a question, changing recipients,
private contributions, and single and group addressing. The latter two
run the bridge against a simulated chat transport and scripted clients.

## Independent turns and continuing a decision

Run `python3 tests/pilot_fresh.py` on a Unix host after the debug build.
The test drives the room through a PTY and uses a simulated Mattermost channel.
A question opened in the room must appear once in the thread without the
model brief. A numbered answer in the thread must change the next question.
A quote expires after ten minutes. Cancellation, changed messages and
repeated delivery must not cause an extra call. The original-code case
changes the working file and checks the content the reviewer actually reads.

`cargo test --locked -p gladsheim-core --test voice` covers admission,
withdrawal, private material, budgets and held sessions. For the two paths
from a decision run `python3 tests/successor.py` and
`python3 integrations/mattermost/check-successor.py`. The stand-ins use
temporary homes and scripted clients. These tests do not contact providers
or a live Mattermost server.

## Forseti: opening plan and moderation turn

An earlier NixOS terminal trial sent one synthetic question about queue
design to Claude Sonnet (low) and applied the proposed roles to the
draft. That trial predates the current plan form. Everything below runs
with scripted clients, temporary homes and no real model.

| Behaviour | Test |
| --- | --- |
| Reply forms, references, standstill, unusable replies | unit tests in `core/src/forseti.rs` |
| Five voices, private note and hidden exchange stay out, session seat refused, `@Name?` gives no turn | `core/tests/forseti.rs` |
| **F5** in a topic draft: one clarifying question answered alone, plan declined, plan applied, one role overridden, attachment kept out of the request | `test_forseti_advice` (PTY) |
| **F5** in a chat draft: declining keeps message, order and roles; accepting sets the proposed order in the First speaker field and the guiding question in the message | `test_forseti_chat_draft` (PTY) |
| **!**: the form takes a focus only, the sent brief is the engine's whatever is typed | `test_forseti` (PTY) |
| **!** on a seat held by a running session is refused with a way on | `test_forseti_refuses_session_seat` (PTY) |
| **;** reads a summary through the engine, `gladsheim forseti` prints plan and summary | `test_forseti_advice`, `test_channel_forseti` |
| `!glad advice`, `clarify`, `adopt` with order and guiding question, `!glad forseti` with usable and unusable summary, nothing sent or decided | `test_channel_forseti` (simulated chat transport) |
| A moderation turn never resumes a session or attaches the notebook | scripted client in `tests/fixtures/harness.py`, notebook and resume tests |
| Decision steps: reply forms, grounds, repetition, missing fact, stop without cost, readable request and reply | unit tests in `core/src/forseti/choices.rs`, `core/tests/choices.rs` |
| **!** → Decide step by step, readable step in the room, stop sends nothing, a number continues, `gladsheim forseti` reads and previews | `test_room_steps` in `tests/pilot_choices.py` (PTY) |
| `!glad step`: mistaken entries send nothing, two answers lead to two different steps, stop, hand-back, unusable reply and `again`, no brief or reply tags in the thread | `test_channel_steps` in `tests/pilot_choices.py` (simulated chat transport) |

Not observed: a real model following the reply form, and the refusal
text for a session seat inside a Mattermost thread.

## Bringing a passage into a conversation

`test_local_atuin` uses temporary Atuin storage with sync off. The NixOS
run exercised the real Atuin CLI with synthetic messages and a scripted
Claude adapter. The test cancels an import, omits a middle line, checks
the preview, opens two sessions of the same model and removes the attachment
before the next round. It inspects all four delivered prompts. The test
requires a local Atuin installation with thread support and a POSIX PTY.
`test_import_text` checks both JSONL formats and stale approvals.
`test_selected_adr`, `test_knowledge` and `test_supersede` use local files.

## Per-room notebook access

Pilot.test_notebook_grants runs the local engine with two scripted clients.
A scoped helper acts from each active checkout. It exercises read, proposal,
append and replacement in a temporary directory, including changed files,
withdrawal, duplicate delivery, hidden proposals, review in a PTY, a profile
change, a fresh audience and restart. Pilot.test_notebook_modes selects each
mode through the CLI and PTY. Pilot.test_scoped_notes verifies generated
records and visibility. These checks cover cooperative helpers, not autonomous
invocation by a particular provider or filesystem confinement.

## A delayed approval on a phone

In an isolated private Mattermost channel, two proposals referenced the
same synthetic repository. The service identity's check mark, a code
from the other thread, an edited question, a superseded check mark after
a bridge restart and a locally aged preview each left the engine empty.
The expiry case advanced the age of the persisted preview by 601 seconds.
In a Chromium mobile viewport the old approval produced a rejection.
Refreshing in that thread retained the corrected question and showed
the change. An owner reaction on the new preview started one pair of
real clients. Replaying the code and restarting the bridge produced no
extra room. Refreshing and explicitly approving the second proposal
started a separate pair. A transient read failure while checking the
second receipt was resolved by reading the thread again. Both threads
reported completion. This was browser emulation with synthetic data.

## Mobile round control and recovery

Two real clients answered a synthetic installation question in a private
Mattermost test thread. In the mobile browser a D20 roll gave A 10 and
B 9. A correction posted while the pair worked created a draft without
another turn. After restarting the bridge, one explicit send started B
then A, matching the engine's rotating order. The test transport raised
a timeout after posting answer 5. The next poll reconciled one matching
post. Deleting it from the test channel produced a missing-answer notice
without republication. A terminal follow-up returned only to this thread.
The phone layout recorded a decision. A separate mobile interruption
paused the other thread, retained the charge and left two missing replies.

The browser used a Pixel 7 viewport in Chromium. The interrupted round
also produced a redundant failure notice. A subsequent change removes
that notice on confirmed interruption, covered by the local bridge suite.

## Assign work from an eight-person review

A private Mattermost thread received an eight-seat Git review created in
the terminal at synthetic revision `535458edb829`. A driver used the
Mattermost API to select H for implementation and C for review, edit the
acceptance criteria and approve the current preview with a reaction.
The order reached `rehearsed`. The eight initial replies used stand-ins.
Approval triggered no further calls or code changes. The test account was
disabled and its token revoked. Separate automated terminal and bridge
checks covered seat selection, profile mismatches and stale approval.

## Reuse a group on a pinned Git project

In a private Mattermost test channel, a driver listed a saved group of eight
and started a separate review of project `demo` at commit `6163f39ee782`.
The engine kept the eight answers hidden until reveal. The context reply
identified the requested project even though another checkout shared its
commit. A follow-up to H reached H alone. Local stand-ins recorded 17 calls
including the eight that established the original group. Temporary access
was revoked. Local checks also exercised unknown names and a seven-turn
project limit for eight people.

## Upgrade a discussion from protocol 10 to 12

Four privately signed ZIPs built from `fcc72f7` passed the upgrade exercise
on NixOS, Ubuntu 26.04, macOS arm64 and Windows 11 26H2. The test rejected
a damaged ZIP, imported the bridge and its assignment module,
and exercised both client directions. A v10 engine already knows the work
command and rejects an implementation plan for a text chat. The v12
channel preview is the incompatible operation. Restoring to a second home
and returning to the original both preserved the two replies, time limit,
remaining turns and settings. The earlier baseline without a compatibility
report was also tested on NixOS. These were disposable test signatures.

## Pending decisions across private threads

A private Mattermost run checked the link returned by `!glad inbox` against
the original Git review, deferred one point and resolved it. The item stayed
visible while deferred and disappeared when resolved. The two initial
answers and one follow-up were simulated. The inbox and decisions added
no calls. Separate checks cover three linked rooms, one unlinked room, page
boundaries, changed and deleted posts, loss of access, and a reassessment
between display and decision, including a new objection at the same version.

## Recovering the same progress receipt

On 18 December the active private Mattermost thread on Mimir returned
the same checkpoint, full revision and 16 remaining replies before and
after a restart of its isolated bridge on Gungnir. The engine held two
fixture answers and 32 manual follow-ups. Reading status left the call
count at two. This tests status recovery, not publication of all earlier
text. The probe was removed afterwards.

The terminal-to-channel pilot also replays the original share request
after reopening the bridge, compares its status to the CLI and checks
that a new pair of answers advances the receipt exactly once. The longer
read-only pilot checks the same receipt through the v1 socket, terminal
and job-scoped skill, including denial of a publication preview from a job.

## Leave after approving the implementation

On NixOS with engine c20edfe, the owner approved a two-call assignment in the
room and immediately quit the terminal client. Codex gpt-6.3-astra (low)
proposed a synthetic install.json. The engine applied it in a private checkout,
ran diff-check+json, and dispatched commit b8d47dc48a8b to Claude Sonnet (low)
in a fresh checkout. Claude passed it. The original checkout stayed unchanged.
Reopening the same room showed the test result. No second dispatch was needed.
This covers owner-approved text changes and built-in checks. No project build,
push or merge was authorized.

Pilot.test_assignment_detach repeats that sequence offline with a delayed
writer, checks a single call is in progress after exit and reads the verdict
after reconnecting. Twelve assignment tests passed including recovery, lost
acknowledgment, scope changes, permissions and a missing prerequisite.

## Multiline input across consoles

A private Windows 11 26H2 ConPTY delivered the CRLF inside a bracketed
paste as Enter and Ctrl-Enter. On 83e498d that opened another form in the
middle of a message. The same two-line input now leaves the room list
empty. Resizing from 60 by 21 to 82 by 28, leaving the draft with Esc and
opening it again kept both lines. F2 queued one manual room with exactly
one LF between the lines. The separate Win32 console test passed as well.

Pilot.test_unframed_message checks that a rejected block prevents sending,
then clears the draft and queues a corrected one. Pilot.test_narrow_draft
checks the single alternate-screen entry and exit, resizing, help, keeping
and discarding separate drafts. The tests use a PTY on NixOS, Ubuntu
26.04 in a container and macOS. A second macOS UID read a control file
but could not list rooms or read the database. The owner reconnected
after SSH disconnect.

These were controlled inputs. Desktop logout and return, Windows account
separation and a visual check in an interactive Windows Terminal remain
open. A scheduled Windows test stayed queued. A separate login failed
before the test executable could run, so neither establishes isolation.

## A missing client in a long model list

With a fresh extracted ZIP on NixOS and an empty temporary CODEX_HOME,
doctor reported a missing Codex sign-in and 45 available Claude profiles.
F7 showed both statuses. Enter on the unavailable Codex row did not
choose Claude. F2 selected the Claude section, and one Sonnet request
succeeded. The test switched the Codex CLI back to its existing signed-in
configuration. On the next F7, F3 reached Codex past all 45 Claude entries.
Esc retained the second question and the previous Sonnet profile. Exactly
one room existed. No credentials were copied or renewed.

Pilot.test_client_switch_in_small_terminal uses a synthetic long catalog,
a 56 by 20 terminal and a missing Claude login. A profile jump never starts
a model. This operator test leaves the unassisted first use trial open.

## Recovering a receipt after removing a client

On NixOS, a retry of the same accepted send after an engine restart and
removal of the client returned the existing receipt. The pilot counted one
invocation across both attempts. A changed request, a new send with a missing
client and reuse with native execution disabled were refused. The local
preflight checks installation. Provider authentication can still fail at run time.

In a separate live run, two Codex 0.177.3 sessions (gpt-6.3-astra, low)
read the same random marker in separate checkouts at one revision. Both
reported usage. After restart the session IDs were distinct before reveal.
On Windows 11 the service account had neither client on PATH. The console
opened and the diagnostic advised installation. No personal login was tested there.

## Windows 11 account boundary

The follow-up on 26H2 used a synthetic home in a directory with an explicit
private ACL. The service account opened the engine. A temporary standard
user in the same VM read a control file from the parent directory. Under
that identity, opening the state database and connecting to the engine's
named pipe both returned access denied. The test supplied the exact pipe
name to the second account. The owner could still list rooms afterwards.
The engine was stopped and the temporary account and home were removed.

The permission checks ran under a second Windows identity in the test
process. They cover neither a switch between desktop sessions nor the
privacy of a custom home in a shared directory. Use a private user
directory. Windows file access depends on its ACL.

## What an independent reader receives

On NixOS and macOS, the trial generator produced three repositories at
8b874e222cf3bc53cd1c8d13ecb3d35f2af2ed4b. Pilot.test_trial_record_for_independent_reader
used the generated question and follow-up with scripted answers. The
record named both reviewers and the decision owner, attributed the
correction to the second reviewer, and retained the line citation and
objection. Pilot.test_reader_copy compared the file saved with **4** to
the CLI output. Only the detailed owner export included the unshared
question and answer.

Core tests distinguished a three-person discussion with no project from
a Git review. A quote kept its source revision after a recheck on a new
commit. The carried point identified each check separately. A missing
reviewer mapping appeared as unknown, and a private supplement was omitted.
These are checks of the exported text. Human comprehension, transfer counts
and the three-way timing comparison remain unmeasured.

## Reopening a thread with several new answers

Pilot.test_open_first_new_answer uses a saved reading position, two new
60-line replies and an engine restart. Before the fix a search jumped to
the second reply while the preview named the first. Opening from a fresh
search and from the index now reaches the first. The next-answer shortcut
moves to the second. Leaving partway through it preserves the bookmark and
the turn list. Pilot.test_second_visit checks that returning to an existing
search still restores the saved offset.
