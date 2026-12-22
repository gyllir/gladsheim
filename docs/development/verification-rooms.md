# Room checks

These [verification records](verification.md) cover terminal rooms,
conversations, guides, packages and the endurance run.

Commit identifiers in this log name revisions of the private development
history before the public start. They do not exist in this repository.
The entries stay as a record of what was tested and when.

**Contents**

- [Owner room on NixOS](#owner-room-on-nixos)
- [Ordered discussions · 2026-12-17 · NixOS x86_64](#ordered-discussions--2026-12-17--nixos-x86_64)
- [Sending a shared question · 2026-12-17 · NixOS x86_64](#sending-a-shared-question--2026-12-17--nixos-x86_64)
- [Conversation and review scenarios · 2026-12-17 · NixOS x86_64](#conversation-and-review-scenarios--2026-12-17--nixos-x86_64)
- [Roles, sources and guided questions · 2026-12-17 · NixOS x86_64](#roles-sources-and-guided-questions--2026-12-17--nixos-x86_64)
- [Addressed room messages · 2026-12-17 · NixOS x86_64](#addressed-room-messages--2026-12-17--nixos-x86_64)
  - [Repeat-use checks](#repeat-use-checks)
  - [Independent checks of a changed revision](#independent-checks-of-a-changed-revision)
  - [Conversation pilot checkpoint on 2026-12-17](#conversation-pilot-checkpoint-on-2026-12-17)
  - [Conversation pilot after fee8900](#conversation-pilot-after-fee8900)
  - [Guide validation, reading position and revision comparison](#guide-validation-reading-position-and-revision-comparison)
- [Local architecture checks](#local-architecture-checks)
- [Local pilot packages and Windows console](#local-pilot-packages-and-windows-console)
- [Local endurance run](#local-endurance-run)

## Owner room on NixOS

An automated operator drove the actual terminal through a private PTY
on 2026-12-17. The input was the synthetic quota fixture from the paired
trial. Claude (sonnet, low) and Codex (gpt-6.1-sol, low) returned separate
answers about the zero boundary. The owner view withheld both bodies
until reveal. Only B received the follow-up, using its Codex session.
It identified 0 and 1 as adjacent inputs. A scripted decision marked as
synthetic was exported to a new Markdown file. The driver verified all
three job IDs, the closed state and zero remaining turns. No team service
was involved. This rehearses the workflow and leaves independent human
readability and the paired usability comparison open.

Offline PTY tests cover model selection through simulated CLIs, cancellation
without spending a turn, pause and resume, and refusal to overwrite an
existing file. The live trial used explicit model profiles. Native status
updates are polled. Partial model text is not streamed.

A second automated terminal exercise on Linux used a topic with two local
clients, updates every 20 seconds and a two-second response target. Claude
favored polling. Codex favored events with ordered replay. The driver
selected the Codex answer as a counterpoint and resumed Claude. The Markdown
export preserved all three job IDs. The decision to benchmark both options
was scripted. The independent reader exercise remains open.

## Ordered discussions · 2026-12-17 · NixOS x86_64

The terminal test used simulated Claude and Codex clients. After reveal, a
single authorization started A then B, then B then A on the next question.
A third question used D20 initiative. The second prompt included the first
reply in each round. The manual CLI test checked the recorded order across
an engine restart, excluded targeted follow-ups and checked the export.
A Rust test forced a tie and a reroll. The adapter tests covered pause,
stop, duplicate starts and stale job IDs. This run used no live providers.

## Sending a shared question · 2026-12-17 · NixOS x86_64

The native room now starts an ordered round on Enter in the message field.
The terminal test enters three questions with simulated reviewers and checks
the order and exact job count without any subsequent start keys. Escape,
an empty message, missing profiles and a concurrent change to the conversation
all leave the question unsent. The earlier separate start step still applies
to a round queued from the CLI.

## Conversation and review scenarios · 2026-12-17 · NixOS x86_64

The terminal test `test_from_idea_to_discussion` uses simulated local CLIs.
It starts from an empty home, selects two profiles and exercises 16 answers
across a brainstorm, a new chat, a proposal review and a Git review.
It checks that a second shared question reverses the order, a pasted line
break survives, both initial reviews stay hidden until reveal and a direct
reply, a quotation and a shared round can follow in the same thread.
Other terminal checks cover stale drafts, cancellation and extension after
expiry. Manual inspection in tmux covered 88×24 and 168×31 layouts.

Separate CLI exercises used synthetic German prompts with signed-in Claude
and Codex in temporary homes. Each used four model turns.

- **Brainstorm** on a free rainy-day activity for four people. Claude
  proposed a museum of ordinary things. Codex added an auction. In the
  second round Codex adapted the museum for a participant with a broken
  leg and Claude proposed a seated museum director. This trial preceded
  the final change to the request identifier used by Atuin recovery.
- **Topic review followed by discussion** of a fictional tool lending club.
  Both answers were hidden before reveal. Both identified the single key
  holder as a risk. With the opening hours fixed in the next message,
  Claude rolled 11 and Codex 7. Claude proposed substitute pickup. Codex
  added advance reservations with named pickup authorization.

The live runs check the CLI path and the content of these replies. The
terminal interactions used fixtures. Neither exercise establishes how
long histories behave near a model context limit or how first-time users
find the controls. Both live runs used a maximum of two shared rounds.

## Roles, sources and guided questions · 2026-12-17 · NixOS x86_64

The core test in `core/tests/meeting.rs` checks separation of role briefs,
hidden answers, stale sends and historical attribution after a role change.
The terminal test `test_room_setup` uses simulated CLIs and ten replies.
It combines a single line selected from a three-line note with a Git
file whose working copy differs from its commit. It also checks cancellation
and editing of a suggested question, swapping roles without swapping
providers, removing a source and reusing a conversation in a brainstorm.
A separate unit test checks the visibility of imported replies.

A live terminal run used four replies in a temporary home. A synthetic
lending club already accepted SMS reservations. It had one key and one
weekly collection hour. The proposal was to build an app. Claude as a
member and Codex as a volunteer operator both used the attached facts
and recommended postponing the app. After reveal, the owner sent a
configured question about testing an alternative with fixed opening
hours. Both suggested asking SMS users whether they could collect at that
time. The second answer largely repeated the first. The subsequent change
to the second speaker's instructions and the addition of historical role
names to shared prompts were checked offline. Their effect on answer
quality remains unmeasured. These runs cover Linux only.

## Addressed room messages · 2026-12-17 · NixOS x86_64

The terminal test `test_mentions_in_room` starts two simulated reviewers,
addresses A and then B, and asks both to respond. B's fixture checks that
the prompt contains A's exact question, answer and provider. Both fixtures
check that the next round contains the two addressed replies. Six replies
use six turns. The test also checks the owner decision export.

`test_conversation_purposes` covers the four entry modes. The separate
`test_discussion` keeps a plain CLI challenge outside the shared context.
`test_addressed_history_upgrade` restores the previous schema and checks
that only an explicitly selected exchange joins room history. It rejects
a stale client request and checks that repeated release uses no turns
and records only one event. The import test includes mentions while
excluding unrevealed answers, isolated checks and unreleased exchanges.

### Repeat-use checks

The offline PTY case `Pilot.test_return_to_deferred_point` selects A with
`[`, presses `c` and accepts the paragraph scope and suggested question
with Enter twice. That is four keystrokes, zero copied passages and no
retyped question. After a restart it finds the deferred point among 30
threads with `/`, three search characters and Enter. The test checks the
source seat and resulting state. The other 28 index entries are synthetic.
`Pilot.test_from_idea_to_discussion` covers brainstorming, chat, topic,
Git review and addressed follow-ups in one terminal. The harness binaries
are fixtures. These checks do not measure human preference or time saved.

### Independent checks of a changed revision

Local exercise on 2026-12-17 with the public Gjallarhorn revisions
`537d7777f28dc3bcd52d649d2aaa731b95b390e5` and
`6a4e045547b8b03aa314531fd1953bf0299266cf`. Both snapshots passed
`tests/test_guard.py::test_restrictive_categories` for the abbreviated
force option. Applying the same outage scenario to both snapshots via
the test helper `attempt` gave these observations.

| Revision | Class recognized | Reason | Response |
| --- | --- | --- | --- |
| 537d777 | yes | class_rule | continue |
| 6a4e045 | yes | judge_outage | block |

The command text was input to the policy evaluator only. The setup was
the first case of `test_restrictive_prefix_keeps_unmatched_judge_floor`
in the second revision, using each snapshot's own helpers and source.

Using scripted manual contributions, the operator recorded the first
point as confirmed and the second as rejected. With `revise --point 2`,
both blind prompts contained just the selected claim and question alongside
the new review instructions. Neither contained the old result or the first
claim. After reveal the point was open. The Markdown decision included both
commit IDs and the two observations after recording the new assessment.
This checks traceability, not model accuracy. The three-way comparison
in [the reader trial](reader-trial.md) still requires human participants.

### Conversation pilot checkpoint on 2026-12-17

At 4088117, the Rust suites passed on NixOS and macOS (26 tests each)
and on Windows 11 (25). Windows ran 22 of 47 CLI checks and skipped 25,
including POSIX terminal coverage. The offline demo ran on all three.
The NixOS CLI run initially failed two checks and the Mac run failed
three (one skipped). The long-answer test expected the old selection
behavior, the mention hint had lost its two-person wording and the
Darwin PTY could split a frame before the third profile. After adjusting
the expectation, restoring the two-person hint and draining the frame,
the affected checks passed on both platforms. This checkpoint includes
fixture agents only. Windows interactive demo coverage uses scripted
standard input, not a native terminal UI test.

### Conversation pilot after fee8900

The full offline check ran with the draft recovery and group-to-record changes.
NixOS passed 26 Rust and 53 CLI tests, including reopening rooms created at
dbf5062. macOS passed 26 Rust and 52 CLI tests with the old-binary check
skipped. Windows 11 passed 25 Rust and 24 CLI tests and skipped 29. The
Windows guest ran cross-compiled executables, the scripted demo and piped
interactive input. It did not run the POSIX terminal tests. The two Unix
runs covered the end-to-end terminal path described in
[the reader trial](reader-trial.md#repeat-use-and-interruption). Reviewer
processes in that path are fixtures. The two-thread adapter used synthetic
events only. Live network delivery, a human comparison and a Windows console
usability trial are still open.

### Guide validation, reading position and revision comparison

The full offline suite at 9ca4265 includes an invalid guide, deferred
branches, a bookmark across restarts and comparisons of recorded evidence.

| Platform | Rust passed | CLI passed | CLI skipped |
|---|---:|---:|---:|
| NixOS | 27 | 55 | 0 |
| macOS | 27 | 54 | 1 |
| Windows 11 | 26 | 26 | 29 |

NixOS used dbf5062 for the upgrade check. macOS skipped that check.
The Windows guest used the same cross-build and scripted demo procedure
as the preceding run. After the suite, the context preview and question
editor were adjusted to show multiline quotations without JSON framing.
The affected terminal tests (test_pick_paragraph and
test_return_to_deferred_point) passed again on NixOS and macOS. The
updated Windows binary was cross-compiled only.

## Local architecture checks

Keep interaction, orchestration and persistence separate. The terminal editor
collects fields and validates profiles. The composer creates one submission.
The core commits the receipt with its jobs. Native workers take responsibility
only after reservation. Room views and model output never act as approval.
Run scripts/check.sh with the lockfile committed. Run cargo audit when
updating dependencies and inspect cargo tree --locked -d. Parallel syn
major versions currently come from different procedural macros. Changing
one major version directly would bypass the upstream version constraint.

The two crates use the same bundled SQLite version. Keep fallible_uint enabled
for checked conversions of unsigned positions and counts at the database
boundary. Exercise restore and legacy visibility whenever this driver changes.

## Local pilot packages and Windows console

The December 17 local build following the SQLite update passed 33 Rust
tests on NixOS and Apple Silicon and 32 on Windows 11. Of 78 Python
pilot cases, 78 ran on NixOS, 77 on macOS and 38 on Windows. The Mac
test path lacked Atuin. The Windows run skips POSIX-dependent fixtures
and other unavailable host capabilities. The Windows binaries were
cross-compiled on Linux and executed on Windows. Both demo paths passed.

On Windows run `python scripts/check-windows-room.py target/debug/gladsheim.exe`
from a checkout after building. The smoke test uses a new console,
an isolated engine and synthetic key events. It opens a chat, enters
two lines, leaves and reopens the editor, and verifies that the room
list stays empty until F2. It checks the stored message in the one
manual room after F2. No native model runs.
Visual quality, input methods, actual Windows Terminal rendering and
human usability still need a reader.

## Local endurance run

With the engine stopped in the chosen test area, run
`python3 scripts/endurance.py /absolute/path/to/gladsheim >run.log 2>&1`
on a host that can stay awake for a day. The test copies the executable,
creates a private temporary home, submits scripted replies about every
five minutes and forcibly restarts the engine every twelve rounds.
Temporary connection failures during boot are expected. Successful rounds
check the remaining budget and the last reply after any restart.

Save the executable SHA-256 separately before starting. After a successful
exit run `python3 scripts/check-endurance.py run.log EXPECTED_SHA256`.
It rejects concatenated runs, short runs, missing samples, inconsistent
restart counts and incomplete shutdown. This measures a local manual engine
under light load. It says nothing about model uptime or concurrent team load.
