# Verification log

Commit identifiers in this log name revisions of the private development
history before the public start. They do not exist in this repository.
The entries stay as a record of what was tested and when.

## Native provider notices

`python3 tests/pilot_limits.py` drives isolated stand-in clients, the
real engine, a terminal and a simulated private thread. It checks warning
and refusal, missing reset, simultaneous clients, a review step, restart,
and a forced failure to store a notice. The tests need a POSIX host.
On Linux, replaying the structured metadata from a Claude five-hour
warning and rejection also reproduced the expected job states. No
provider login or live channel is required by this suite.

## Windows launch and console checks

On 19 December 2026 the single-user pilot was checked on two different
systems. The build stamps below identify the tested artifacts. Repeat
the [PowerShell check](../README.md#windows-11-with-powershell) for a
different package and keep its version alongside the result.

| System and build | Observed | Remaining limits |
|---|---|---|
| Windows 11 Pro 26H2, OS build 26300.10251, ZIP `7f52693` | The desktop test report records matching checksums, version output, `doctor`, scripted and interactive offline demos and a chat with two held seats. | The original console script typed `q` into the chat field. It reported `ROOM_OK` after the script was changed to press Esc before quitting. Piped replies could retain CRLF in this build. |
| Windows Server 2025, CI build `094543b` | The revised console check returned `ROOM_OK` with the release executable. This build also normalizes CRLF for piped replies, answers and briefs. | The Rust suite reported 11 failures in source management, one in GitHub input validation and one in checkout identification. The pilot run reported failures in `test_rescue` and `test_rescue_temp`, an error in `test_draft_recovery` and 128 skips. |
| Windows 11 Pro 26H2, OS build 26300.10251, ZIP `30728b3` | The checksums matched and the version output named the build. The chat with two held seats stored piped replies with LF. The unchanged console script from the ZIP returned `ROOM_OK`. Six interactive demo runs finished in 2 to 8 seconds. | The commands ran through the virtual machine's guest agent as SYSTEM in a console without a visible desktop. Nobody looked at the screen. No live client and no Git source was used. |
| Windows Server 2025, CI build `81b5beb` | CI passed on Ubuntu, macOS and Windows. The Windows release executable returned `ROOM_OK`. | Windows ignored 13 Rust tests. Of 178 pilot tests, 47 passed, 129 were skipped and two had expected failures. |

The later run changed both the program and the tests. The snapshot
publisher now checks for an existing destination before renaming on
Windows. Twelve tests using incompatible Git path fixtures were marked
ignored on Windows. The draft recovery test requires a Unix terminal.
The two rescue tests still fail on Windows because of the checkout path
prefix. They count as expected failures. Check recovery on a disposable
copy before relying on it for work you cannot replace.

A launch check answers whether that executable can start. The console
check additionally exercises draft handling and a manual turn in a
temporary home. Neither establishes that Git operations, recovery or
live model sessions work on another host. Earlier entries below describe
the revisions tested at the time.

## W01 · 2026-12-17 · NixOS x86_64

Run `timeout 45 python3 scripts/probe.py` from the developer checkout. Requires
locally signed-in CLIs. User-configured startup hooks can run. The script
sends only control messages in a temporary Git repository. It prints counts,
never account identifiers, model responses or credentials.

| Native path | Observed | Still unproven |
|---|---|---|
| Claude Code 2.1.346 | Logged in, stream-json initialize returned 16 model entries and four startup hook replies | Model turn, effort honored, Gjallarhorn enforcement, tool approval, usage, interrupt, resume |
| Codex 0.177.3 | stdio app-server initialize, account/read ChatGPT, model/list nine entries with effort | Same, including hook delivery |

A startup hook reply proves neither tool enforcement nor a specific hook.
A model list does not guarantee account access to all entries. No prompt,
API fallback, subscriber delegation, or team credentials were used. Live
automated reviews remain gated. The owner-operated manual path can be
developed and tested separately. Do not treat fixtures as live reviews.

## Local manual slice · 2026-12-17 · NixOS x86_64

After cargo build, python3 tests/pilot.py checks the binary via a Unix
socket with synthetic inputs. Includes two PTY attaches alongside the CLI,
private directory mode, duplicate engine refusal, separate commit clones,
both root choices, changed checkout refusal, concurrent claims, pause,
timeout, crash and restart, uncertain delivery, blind answers, one targeted
challenge, immutable decision and Markdown output. No automatic model
invocation. A same-user reader with database access can see drafts.

## Native transport and recovery · NixOS x86_64

The extended probe created an ephemeral Codex thread. The response
confirmed the OpenAI provider, readOnly sandbox and never approval policy.
No turn was submitted. A real Atuin 18.26.0 installation processed synthetic
messages in an isolated profile. Missing and unrelated messages could not
establish a match. The local status report exposed no captured message body.

The process fixtures exercise both protocols, including cross-thread
filtering, duplicate dispatch refusal, lost replies and unexpected approval
requests. The Rust delivery tests cover competing reservations, crash
boundaries and late answers. A clean checkout of d4ca340 built and ran the
offline demo, three Rust tests and seven executable tests, including the
optional Atuin test. Formatting and Clippy passed.

### Owner-only experiments

Use this path only with a trusted test account, a reviewed CLI configuration
and synthetic data. Review [Claude's authentication guidance](https://code.claude.com/docs/en/legal-and-compliance)
and the [Codex App Server guidance](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server)
for your intended use. Verify access, billing and automation rights first.
The CLI checks an owner sign-in. It cannot verify your contract or account
limits. Do not expose this engine to a team or untrusted code.

1. Stop the manual engine with `gladsheim shutdown`. In a separate terminal
   run `gladsheim engine --enable-native`. Use a private GLADSHEIM_HOME.
2. Create a review and inspect each prompt and checkout before submission.
3. Instead of the manual start and answer pair, submit one explicit
   `gladsheim run JOB codex --model MODEL --effort low` or
   `gladsheim run JOB claude --model MODEL --effort low`. Use a model
   available in the chosen account. Each job is single-use.
4. Check `gladsheim show REVIEW` before revealing. A queued response only
   acknowledges a local reservation. On failure check `recover JOB`.
   Inspect the native client independently if the outcome is uncertain.

The worker launches a fresh process for each job and requests read-only
behavior for reviewers. Claude uses Read, Glob and Grep with strict MCP
configuration and without user, project or local settings, so configured
hooks do not run. Hooks and connectors can still act in the sessions the
owner connects. Fresh Codex clients skip the owner's MCP configuration and
disable apps, plugins and hooks. Unexpected control requests halt the attempt.
A fresh client stops at the room or assignment
deadline or after 30 minutes without an event. The separate Claude
sign-in check has a ten-second limit. Local termination does not establish
remote cancellation. Native session continuation, enforcement
of tool hooks, complete usage reporting and true pause remain unverified.

OpenAI's permission profiles are in beta. The experimental app-server
schema exposes `activePermissionProfile` and `runtimeWorkspaceRoots` on
start and resume. The engine requests `gladsheim` and checks the reported
profile, working copy, network and write limits before sending a prompt.
The legacy sandbox summary cannot show denied reads. **We rely on a local
probe for that check.** Each start runs `codex sandbox -P gladsheim` with
the same private home and working copy. The command must open `.git/HEAD`
and fail to open a new private file and the owner's own `auth.json`. A
missing result, a failed command or access to either file blocks the turn.
There is no fallback.
`gladsheim doctor` repeats the check with a temporary working copy.
The probe samples two denied files. It cannot verify every tool or path.

The current worker treats a Claude init message as a session acknowledgement.
Only a matching successful terminal event supplies a result.

### Pilot exit check

Run the same two independent reviews manually and through the pilot, using
the same committed example, accounts, models and question. Keep intermediate
results private until both replies arrive. Record transfers between windows,
submitted turns, elapsed seconds, missing attribution and any manual recovery.
Have another person identify the decision, dissent, evidence and revision
from the exported document alone. Avoid collecting raw personal transcripts.
Defer team and write-mode work until the local acceptance criteria hold.

## Six personal review turns · 2026-12-17 · NixOS x86_64 · 2536592

The owner authorized six short turns with synthetic data using their own
signed-in CLIs. No API credentials, team identity or shared account. Earlier
transport-only results above describe the preflight stage.

Both paths used separate checkouts at
`e37b94402222f3e2a1f2be749e82d1f26a0d5418` and the same two-line quota
example. The prompt supplied the full code and requested no tool use.
Claude Code 2.1.346 used the sonnet alias, Codex 0.177.3 used gpt-6.1-sol.
Both requested low effort. The third request went only to Codex in a fresh
session. The [actual export](examples/quota-decision.md) contains genuine model
answers and a scripted test decision. No human approval is implied.

| Measurement | Direct CLI | Gladsheim |
|---|---:|---:|
| Claude initial answer | 7.3 s | 6.5 s |
| Codex initial answer | 8.9 s | 10.1 s |
| Codex follow-up | 9.7 s | 10.1 s |
| Sum of elapsed turn times | 25.9 s | 26.7 s |
| Model turns | 3 | 3 |
| Initial question submissions by the caller | 2 | 1 |
| Manual recovery operations | 0 | 0 |

Single scripted comparison. The direct driver submitted the same input twice.
Gladsheim added a job header, recorded both answers and routed the follow-up.
No clipboard operations were timed. The follow-up was prepared in advance.
Setup, deliberation, export and time between turns are excluded. The engine
was polled every 250 ms. Differences in response length and startup work
preclude a performance claim.

Both paths identified the incorrect zero case. Codex checked 0 and 1 on
follow-up. The first Gladsheim reply was hidden before reveal. The two
initial replies carried distinct labels. Atuin matched all three Gladsheim
requests by session, job and revision. No label appeared in the captured
user prompts. No tool-use blocks were observed. Both transports returned
usage data. The event log held three claims, three starts, three completions,
one challenge and one reveal. Exhaustion prevented a further challenge.
The local engine was shut down. Recovery did not resubmit work.

Limits observed in this run

- Claude answered in German despite a request for English. The initial label
  format also varied. Model prose is unsuitable as a workflow control signal.
- Codex status after shutdown of each worker was notLoaded. Claude status was
  unknown. Atuin corroborated submission, without proving completion.
- No tool permissions or actual hook enforcement were exercised. Native
  interruption, process loss mid-turn, session continuation, cross-platform
  behavior and shared memory isolation remain open.
- No independent reader has assessed the export. An interactive comparison
  with a human doing the handoffs remains outstanding.

## Cross-platform checks on 2026-12-17

All three hosts passed the three delivery tests and the offline demo.
NixOS passed nine Python integration tests. Apple silicon macOS passed
eight with Atuin skipped. Windows 11 Pro 23H2 passed six with Unix PTY,
executable fixtures and Atuin skipped. The Windows run used cross-built
GNU binaries, portable Git and Python under the guest agent's SYSTEM
account. Interactive desktop sessions, logout and cross-account isolation
still need separate checks.

After building the debug binary, an account owner can opt into two real
requests against a disposable Git repository. This consumes subscription
quota. Check local harness settings and hooks first. The harnesses can
retain transcripts even after the temporary checkout is removed.

```sh
python3 scripts/live-read.py --authorize-owner-test --codex gpt-6.1-sol
```

The test withholds a random file value from the prompt and compares both
answers after reveal. The full value must appear as a distinct token.
Reviewers may include commentary or Markdown. On macOS Codex 0.174.0 returned a completed answer
despite a broken tool transport. Direct CLI execution reproduced the error.
After upgrading to 0.178.0 both agents returned the value. A completed
turn and reported usage alone do not establish file access.

Two separate Claude sessions on NixOS using the same model identified
the equality case. Stopping Codex after startup left the job uncertain
with no automatic retry. Remote cancellation remains unverified.

A fresh Claude session on macOS received only the example export and
recovered the decision, objection, evidence, commit and lack of human
approval. A human usability trial remains open.

Both reviewers passed the random-value check on NixOS and macOS.
Windows native model sessions have not been tested.

The offline native fixtures on NixOS and macOS also read a common external
file. The second reviewer starts after the first draft is complete. Its
prompt excludes the draft marker. Revising the source reference at the same
commit starts a fresh round without the earlier reference. This checks
Gladsheim's disclosure behavior with cooperative harnesses. The caller must
identify source changes explicitly. A shared writable memory can still pass
information outside Gladsheim.

## Recovery across engine restarts

On NixOS and macOS the opt-in random-value test restarted the engine after
each completed turn, before reveal. Both job traces, session IDs, hidden
results and remaining budgets survived. Claude live status was unknown.
Codex reported `notLoaded`. Neither status alone verifies the answer.
This test recovers a review from durable state. It does not resume a live
model conversation.

The offline suite on both hosts passed four Rust tests, including a late
worker reply before and after owner reconciliation. The harness fixture
kills the engine mid-turn, starts a new engine and checks the exported
source after manual recovery. Older exports cannot be reclassified from
their text alone. Windows coverage above predates these checks.

## Local pilot follow-up

The terminal test now follows a review across reveal and decision. It
checks that the first answers stay hidden, then navigates to the end of
a long reply and reads the remaining objection. On NixOS the Atuin test
also moves HEAD between preview and approval and checks that the old digest
cannot authorize a review of the new commit.

The live NixOS run of `scripts/live-read.py --pair` with the owner opt-in and
explicit Codex model returned both random values after restart. The offline
partial-start test changes B's checkout before submission. A starts once,
the pair retry fails, and only B starts after its checkout is restored.

The local engine restart test leaves one job queued and another started.
Two recovery passes release exactly one turn and keep the started job
uncertain. The owner must resolve it before resuming.

The blocked-input test uses a local Codex fixture that acknowledges a new
thread and stops reading before the 60,000-character question arrives.
On Linux and macOS, stop ended the direct child and released a file lock
held by a helper in the same process group within the test window.
This is a local process check. It cannot confirm provider-side cancellation.

## Optional Gjallarhorn check on POSIX

With explicit owner authorization and a trusted local Gjallarhorn executable:

```sh
python3 scripts/live-read.py --authorize-owner-test --pair --gjallarhorn /path/to/gjallarhorn
```

This submits two real Claude Code requests using the same model. A temporary
launcher supplies an additional Read hook for this process only. The policy
allows the first checkout's sample file and denies the second. Both seats
receive the same question. The test checks the random value, distinct session
IDs and both policy decisions in the temporary audit log. The temporary
files disappear on exit. The CLI may retain its own session history.

On NixOS both turns completed. Only A returned the random value. The audit
recorded allow/continue and deny/block. This demonstrates that a completed
model turn can contain a refused action. The scope is Claude Code Read.

On the live Claude Read test the denied seat carried `tool_issue: true`
after reveal. The allowed seat had no flag. The app stores a per-job flag
without tool payloads. Offline tests cover foreign-session Claude events,
foreign-turn Codex events, a failed Codex command and hidden warnings before
reveal. An error may have been followed by a successful alternative.

## Explicit continuation

On NixOS the owner-authorized live test with `--pair --follow-up` used four
turns. After both original answers, an engine restart and reveal, each
reviewer recalled its own previous job UUID without the UUID in the new
question. Both harness session IDs matched their respective prior jobs.
The offline fixtures reject another seat and a changed model before
reservation. The test only covers private, unchanged local sessions.

The same four-turn continuation test passed on macOS with the same two
reviewers. A separate NixOS `--system-temp --pair` run left GLADSHEIM_WORK
unset and pointed the operating system temp variables at a disposable
directory. Both live reviewers received distinct checkouts of the expected
commit and returned the random value.

## Local status documents

Claude sign-in checks and Atuin imports accept one complete JSON document
up to 8 MiB and require a successful command exit. Linux and macOS fixtures
cover a valid sign-in document followed by exit 1 and a valid prefix with
invalid content past the size limit. Local Claude discovery also returned
a model list on NixOS without starting a turn.

## Offline snapshot experiment

The Rust snapshot tests save a synthetic, quiescent worktree into another
directory, including untracked files, empty directories and binary edits.
They compare SHA-256 receipts and restore into a fresh directory. They
exclude Git metadata and reject symbolic links, reparse points, special
files and nested Git metadata. Only use private storage and trusted
worktrees. Ignored files may contain secrets. The copy has no encryption,
ACL preservation, crash durability guarantee or automatic deletion.
These library tests do not activate write-capable agents or cleanup.

## Test workspace ownership

The executable suite explicitly sets GLADSHEIM_WORK inside each test's
temporary directory. Both default checkouts must resolve to that directory.
An earlier Windows service-account run left disposable clones under
SystemTemp despite TMP and TEMP overrides. Windows Setup subsequently
failed to move one such directory. The live OS-temp override experiment
now runs only on POSIX. Normal live checks use a private workspace on
all platforms. Keep test runs separate from operating system upgrades.

## Codex hook lifecycle

Run `python3 scripts/check-codex-hook.py` on POSIX with Python 3.11+,
Git and Codex CLI. A disposable profile trusts only the generated test
hook after checking its untrusted state. A loopback server supplies a
scripted read request and final answer. The hook rejects the request.
The test requires both a matching blocked PreToolUse notification and a
completed turn. It uses no signed-in model or real repository.

NixOS Codex 0.177.3 and macOS Codex 0.178.0 both produced this sequence.
The separate Gladsheim harness fixture checks that the warning appears
only after reveal and excludes unrelated turns and raw hook messages.
This does not test a managed organization policy or a live provider.

## Local account boundary on Linux

Run `CARGO_TARGET_DIR=target/check python3 scripts/check-local-identity.py`
after the normal checks. This requires util-linux, enabled user namespaces
and subordinate UID and GID ranges. The owner starts a disposable manual
engine. A second mapped UID reads a control file and runs the same CLI.
It must be denied by the CLI and independently by the OS on the Unix
socket and database. The owner then reconnects and shuts down the engine.
NixOS passed. This covers separate UIDs, not a logout or a hostile process
running under the owner's own UID.

## Session boundaries

On the Mac, a separate SSH session ran `up` and `list` against a fresh
GLADSHEIM_HOME using the build at 992a825. After disconnect, a second
session listed reviews, saw `already running` from `up` and shut the
engine down. This verifies SSH disconnect on this host. A full desktop
logout with the final user session ending remains untested.

## Pause before a local start

If the user pauses after a local native reservation but before its claim,
the worker releases the reservation and leaves the review paused. The
regression test checks that no adapter starts, recovery cannot refund
twice and only an explicit resume permits preparation again. The existing
post-claim crash tests keep that turn charged and uncertain.

## Local worker lifecycle

`trace` and `recover` expose `local_worker` separately from delivery.
An active worker may still be shutting down after a stop. The engine
records the answer and finishes the worker in one transaction. On restart
only a stored answer from the fresh client with completed delivery lets the
engine mark its worker finished. Other active workers become unknown.
A manual answer must wait until the worker has finished.
The owner can confirm that an unknown client process is gone with
`gladsheim recover JOB --ended`. This records the confirmation and leaves
delivery unchanged. Older or manual runs can have no worker record.
Detached helpers and remote models may keep running after a worker
finishes or a review stops.

## Windows 11 Pro 26H2, build 26300.9457

The pilot at 245f080 passed 16 Rust tests, 12 executable checks and the
offline demonstration on a disposable working directory under the guest
agent's SYSTEM account. Five POSIX checks were skipped. The package
included the CLI, four Rust test programs, scripts and the review skill.
No Gladsheim checkout remained in Windows SystemTemp. Native reviewer
sign-in, desktop logout and a second Windows user remain untested.

## Local transport and Windows 11 Pro 26H2, build 26300.10251

A client sent the first byte of a request and held its connection open.
A second client successfully listed reviews while the first remained
connected. The engine allows three seconds to receive one local frame and
five seconds to send a reply. This does not limit the time spent processing
a valid command or provide protection against repeated connections.

The updated Windows guest passed 17 Rust tests and 13 CLI checks with
five skips under SYSTEM. Both the scripted demonstration and a PowerShell
replay of the interactive choices r, b, f produced a decision. The replay
used the cross-built executable and checked the saved file. A local Windows
source build and an interactive desktop account remain unverified.
NixOS passed 18 Rust and 18 CLI checks. macOS passed 18 Rust and 17 CLI
checks with one skip.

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

## Private Mattermost bridge, December 17

The [one-owner pilot](../integrations/mattermost/README.md) was exercised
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

### Sharing a revealed Git review in either direction, 18 December 2026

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

### Losing the engine response after both clients start, 18 December 2026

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

### First question from a ZIP, 18 December 2026

On NixOS the extracted binary reported both local clients signed in before
creating any state. A fresh engine answered a synthetic weekday question
with one real Claude Sonnet turn at low effort. The client check itself
started no model turns.

The automated terminal trial in `Pilot.test_zip_first_question` uses simulated
clients in a separate extracted ZIP to control login state. It covers a missing
Claude login, starting with Codex alone, refreshing after login while editing
a draft, project defaults and a broken profile. These are operator and
automated checks. An unassisted first-time reader trial is still outstanding.

### Returning to a deferred installation question, 18 December 2026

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

### Two roles with one model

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

### Corrections during a turn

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

### A shared note and private first drafts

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

### Recover the same review from several clients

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

### Checking an excerpt against a revision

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

### Independent turns and continuing a decision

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

### Forseti: opening plan and moderation turn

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

### Bringing a passage into a conversation

`test_local_atuin` uses temporary Atuin storage with sync off. The NixOS
run exercised the real Atuin CLI with synthetic messages and a scripted
Claude adapter. The test cancels an import, omits a middle line, checks
the preview, opens two sessions of the same model and removes the attachment
before the next round. It inspects all four delivered prompts. The test
requires a local Atuin installation with thread support and a POSIX PTY.
`test_import_text` checks both JSONL formats and stale approvals.
`test_selected_adr`, `test_knowledge` and `test_supersede` use local files.

### Per-room notebook access

Pilot.test_notebook_grants runs the local engine with two scripted clients.
A scoped helper acts from each active checkout. It exercises read, proposal,
append and replacement in a temporary directory, including changed files,
withdrawal, duplicate delivery, hidden proposals, review in a PTY, a profile
change, a fresh audience and restart. Pilot.test_notebook_modes selects each
mode through the CLI and PTY. Pilot.test_scoped_notes verifies generated
records and visibility. These checks cover cooperative helpers, not autonomous
invocation by a particular provider or filesystem confinement.

### A delayed approval on a phone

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

### Mobile round control and recovery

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

### Assign work from an eight-person review

A private Mattermost thread received an eight-seat Git review created in
the terminal at synthetic revision `535458edb829`. A driver used the
Mattermost API to select H for implementation and C for review, edit the
acceptance criteria and approve the current preview with a reaction.
The order reached `rehearsed`. The eight initial replies used stand-ins.
Approval triggered no further calls or code changes. The test account was
disabled and its token revoked. Separate automated terminal and bridge
checks covered seat selection, profile mismatches and stale approval.

### Reuse a group on a pinned Git project

In a private Mattermost test channel, a driver listed a saved group of eight
and started a separate review of project `demo` at commit `6163f39ee782`.
The engine kept the eight answers hidden until reveal. The context reply
identified the requested project even though another checkout shared its
commit. A follow-up to H reached H alone. Local stand-ins recorded 17 calls
including the eight that established the original group. Temporary access
was revoked. Local checks also exercised unknown names and a seven-turn
project limit for eight people.

### Upgrade a discussion from protocol 10 to 12

Four privately signed ZIPs built from `fcc72f7` passed the upgrade exercise
on NixOS, Ubuntu 26.04, macOS arm64 and Windows 11 26H2. The test rejected
a damaged ZIP, imported the bridge and its assignment module,
and exercised both client directions. A v10 engine already knows the work
command and rejects an implementation plan for a text chat. The v12
channel preview is the incompatible operation. Restoring to a second home
and returning to the original both preserved the two replies, time limit,
remaining turns and settings. The earlier baseline without a compatibility
report was also tested on NixOS. These were disposable test signatures.

### Pending decisions across private threads

A private Mattermost run checked the link returned by `!glad inbox` against
the original Git review, deferred one point and resolved it. The item stayed
visible while deferred and disappeared when resolved. The two initial
answers and one follow-up were simulated. The inbox and decisions added
no calls. Separate checks cover three linked rooms, one unlinked room, page
boundaries, changed and deleted posts, loss of access, and a reassessment
between display and decision, including a new objection at the same version.

### Recovering the same progress receipt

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

### Leave after approving the implementation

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

### Multiline input across consoles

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

### A missing client in a long model list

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

### Recovering a receipt after removing a client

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

### Windows 11 account boundary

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

### What an independent reader receives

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

### Reopening a thread with several new answers

Pilot.test_open_first_new_answer uses a saved reading position, two new
60-line replies and an engine restart. Before the fix a search jumped to
the second reply while the preview named the first. Opening from a fresh
search and from the index now reaches the first. The next-answer shortcut
moves to the second. Leaving partway through it preserves the bookmark and
the turn list. Pilot.test_second_visit checks that returning to an existing
search still restores the saved offset.
