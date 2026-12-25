# Verification log

Commit identifiers in this log name revisions of the private development
history before the public start. They do not exist in this repository.
The entries stay as a record of what was tested and when.

For conversation and bridge checks see [room checks](verification-rooms.md)
and [Mattermost and follow-up checks](verification-mattermost.md).

**Contents**

- [Virtual machines](#virtual-machines)
- [Native provider notices](#native-provider-notices)
- [Windows launch and console checks](#windows-launch-and-console-checks)
- [W01 · 2026-12-17 · NixOS x86_64](#w01--2026-12-17--nixos-x86_64)
- [Local manual slice · 2026-12-17 · NixOS x86_64](#local-manual-slice--2026-12-17--nixos-x86_64)
- [Native transport and recovery · NixOS x86_64](#native-transport-and-recovery--nixos-x86_64)
  - [Owner-only experiments](#owner-only-experiments)
  - [Pilot exit check](#pilot-exit-check)
- [Six personal review turns · 2026-12-17 · NixOS x86_64 · 2536592](#six-personal-review-turns--2026-12-17--nixos-x86_64--2536592)
- [Cross-platform checks on 2026-12-17](#cross-platform-checks-on-2026-12-17)
- [Recovery across engine restarts](#recovery-across-engine-restarts)
- [Local pilot follow-up](#local-pilot-follow-up)
- [Optional Gjallarhorn check on POSIX](#optional-gjallarhorn-check-on-posix)
- [Explicit continuation](#explicit-continuation)
- [Local status documents](#local-status-documents)
- [Offline snapshot experiment](#offline-snapshot-experiment)
- [Test workspace ownership](#test-workspace-ownership)
- [Codex hook lifecycle](#codex-hook-lifecycle)
- [Local account boundary on Linux](#local-account-boundary-on-linux)
- [Session boundaries](#session-boundaries)
- [Pause before a local start](#pause-before-a-local-start)
- [Local worker lifecycle](#local-worker-lifecycle)
- [Windows 11 Pro 26H2, build 26300.9457](#windows-11-pro-26h2-build-263009457)
- [Local transport and Windows 11 Pro 26H2, build 26300.10251](#local-transport-and-windows-11-pro-26h2-build-2630010251)

## Virtual machines

On 25 December 2026 reviewers ran in Docker Sandboxes 0.57.0 with a small
repository whose tests fail because of a planted bug.

| Check | NixOS x86_64 | macOS 27, Apple silicon |
|---|---|---|
| Clone in the VM holds the reviewed commit at the same path | yes | yes |
| Without a sign-in the question is not handed over and the VM is removed | yes | yes |
| Claude and Codex answer in one room, run the tests and find the bug | yes, 21 seconds | not tried |
| After `kill -9` of the engine the next start removes its VM and leaves another one alone | not tried | yes |
| The clients' own login files are unchanged | yes | yes, Codex only |

The first Codex answer failed. Gladsheim had chosen the provider for billed
API use, which refuses a subscription. It now requires the one Docker
Sandboxes sets up for a subscription. Docker does not list NixOS as a
supported system. Windows was not tried. `tests/pilot.py` covers the same
paths with a stand-in for `sbx` and needs no VM.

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
the [PowerShell check](../install.md#windows-11-with-powershell) for a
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
session. The [actual export](../examples/quota-decision.md) contains genuine model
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
