# Councils and independent reviews

Start a council by hand or ask two fresh clients. In a review the first
opinions stay hidden until you reveal them. Then [check the points and
record your decision](decisions.md). For a moderator or a sequence
of questions see [Forseti and guides](moderation.md).

**Contents**

- [Run your first council](#run-your-first-council)
- [Start two local reviewers](#start-two-local-reviewers)
  - [Project instructions](#project-instructions)
  - [Codex file access](#codex-file-access)
  - [Run commands in a virtual machine](#run-commands-in-a-virtual-machine)
  - [Provider limits](#provider-limits)
  - [Profiles and concurrent starts](#profiles-and-concurrent-starts)
- [Reuse roles and models](#reuse-roles-and-models)
- [Reuse a group](#reuse-a-group)
- [Review a change](#review-a-change)
- [Move from review to discussion](#move-from-review-to-discussion)
- [Ask both reviewers after reveal](#ask-both-reviewers-after-reveal)
- [Continue one reviewer's session](#continue-one-reviewers-session)

## Run your first council

Run these commands from the Gladsheim checkout in a POSIX shell.
Replace the example path with an existing local Git repository.
A subdirectory selects the entire enclosing repository at the chosen commit.
Use the repository root explicitly when working inside nested projects.
Working copies are in the home. An optional GLADSHEIM_WORK directory must already exist outside the source.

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
REVIEW holds the ID. If the reply times out, preparation may still finish.
Check `gladsheim list` before repeating the command. The default duration is one hour. Budget counts starts, including
uncertain ones. It does not impose a monetary limit.

```sh
JOB_A=$(gladsheim prompt "$REVIEW" a --id-only)
gladsheim prompt "$REVIEW" a
gladsheim start "$JOB_A"
```

Check the displayed job matches JOB_A before running start. Only
submit the prompt if start reports `"new": true`. Open a fresh reviewer
session in the returned checkout. Give the reviewer just that prompt.

For compatible agents, [the bundled skill](../skills/gladsheim-review/SKILL.md)
uses GLADSHEIM_JOB set to the assigned job UUID in the reviewer's environment.
Leave it unset in the owner's terminal.

After a disconnect, press **5** in the room or run
`gladsheim --json progress "$REVIEW"`. Compare the checkpoint with
the one in [Mattermost](mattermost/use.md#read-a-terminal-review-on-mobile).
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
`--question TEXT` for a replacement question after reveal. Both require one
remaining turn per reviewer. The new round inherits the deadline and remaining budget.
For a Git review, supply one to eight `--reviewer` flags to label seats in order. Set the budget to cover all seats. The revision keeps the same seats.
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
running. Paused, stopped or uncertain reviews return an error. So do
unsent requests and client failures in the current round. Success reports
the phase and counts only answers. Only `reveal` opens the blind round.

If a client or VM fails before sending, or the client needs a new login,
the turn stays ready and costs nothing. Fix the cause on the named host
and use `gladsheim run JOB PROVIDER` with the same model and effort.

A provider refusal, a failed turn or an empty final reply spends the turn.
The room marks the answer missing. It shows a shortened, masked provider
message when available. An approved next seat can continue. A usage limit
leaves the next seat ready for manual start. Only the owner can
[schedule a continuation](#provider-limits). If the connection ends without a receipt, check
[delivery](maintenance.md#control-and-recovery) first.

### Project instructions

Keep the rules for your agents in the project and commit them. Fresh
clients read `AGENTS.md` and `CLAUDE.md` from their working copy. Codex
takes `CLAUDE.md` if there is no `AGENTS.md`. Claude reads both. Neither
gets the owner's personal instructions, skills or hooks, and hooks from
the project stay off. Sessions you connect yourself keep their settings.

### Codex file access

On Linux, macOS and Windows, fresh Codex clients use a private `CODEX_HOME`
per room and seat or per assignment step. They skip the owner's
`~/.codex/AGENTS.md` and MCP servers. The prompt omits personal skills,
including those in `~/.agents/skills`. Apps, plugins and hooks are off.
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

### Run commands in a virtual machine

By default Claude reviewers only read and search files, and Codex runs commands
without network or write access. Most tests and builds need more. In a virtual
machine (VM) both may run them. This is optional and chosen per room. It uses
[Docker Sandboxes](https://docs.docker.com/sandboxes/) (`sbx`) on the engine host.

**Set it up once** as the engine owner.

1. [Install `sbx`](https://docs.docker.com/sandboxes-cli/install/). The page
   lists the supported systems. Gladsheim was tried with version 0.57.0 on
   Linux and on macOS with Apple silicon, not yet on Windows. `sbx` must be on
   the PATH of the engine. Docker Desktop is not needed. To use version 0.57.0
   without a Docker account run `sbx settings set feature.optional-login true`
   and `sbx daemon restart`.
2. Choose the network rules with `sbx policy init balanced`. This allows AI
   services, package indexes and sites such as GitHub, so a reviewer could
   send project content there. Block single hosts with `sbx policy deny`.
3. Sign in for each provider you use. For Codex run
   `sbx secret set openai --oauth`. For Claude start `sbx run claude` in an
   empty folder and enter `/login`. The VMs only get placeholders. Keep the
   normal logins of both clients too. Gladsheim checks them when you send a
   question. `gladsheim run` for a single turn needs only the login of the VM.

**Switch it on for a room.** Turns reserved from then on run in a VM.
If the setting changes during a client check, the turn stays ready for a
manual start.

```sh
gladsheim vm "$REVIEW" on
gladsheim vm "$REVIEW" off
```

| Where | How |
|---|---|
| Terminal room | **Shift+V**, offered when `sbx` is installed |
| Mattermost thread | `!glad vm on` or `!glad vm off` |
| Second opinion in a new room | `gladsheim second --repo . --vm "Question"` |

New rooms start without VMs. A conversation that starts right away therefore
answers its first question without one.

**What happens in a turn**

- Each turn gets its own VM. Gladsheim checks that its clone holds exactly the
  reviewed commit and only then hands over the question.
- The VM can read the reviewer's private checkout, never the original
  repository, your home or another reviewer's draft.
- The engine records the answer before removing the VM. Shutdown waits
  for removal to finish.
  Removing the VM discards every change made there. If the
  engine was killed, its next start removes the VMs it left behind.
- If the VM does not start, holds another commit or lacks a login, the
  reviewer never receives the question. Nothing runs without a VM instead.
- An exported decision says how many turns ran in a VM. A turn whose VM could
  not be set up does not count. An interrupted turn or a failed login does.

**Limits**

- A turn in a VM cannot be [continued](#continue-one-reviewers-session),
  even after you switch VMs off. Start a fresh client to read the room's history.
  If the VM failed before the prompt was sent and you ran the same turn
  on the host, you can continue that host session.
- [Assignments](assignments.md) run without a VM. The project test and its
  setup always run on the engine host, also in a room with VMs. An agent in
  a VM starts without the installed dependencies.
- A VM uses 4 CPUs and up to 4 GB of memory. Two reviewers need both at once.
  Change the size with `cpus` and `memory_gb` under `[vm]` in the
  [config.toml](../examples/config.toml) of your home.
- `sbx` starts no VM while a Mac sleeps. Keep the engine host awake.

### Provider limits

Watch the line below each participant for a **provider limit**. A warning
leaves the answer readable. Even at full usage the current answer can
finish. If the provider refuses a turn, check the affected seat and reset
time (UTC) in the room, `gladsheim show "$REVIEW"` or `!glad status` in
its private thread. For a work order, open its status to see the affected
step. If no reset is reported, check the provider: nothing can be scheduled then.
Inspect uncertain delivery with `gladsheim recover JOB` before deciding how to continue.
By default a reset never resends a request. Spent turns stay spent.

With native execution enabled, the owner can schedule **one attempt** per
room for 60 seconds after a reported reset. Use
`gladsheim resume ROOM --at-reset`, press **U** in the room or send
`!glad resume at reset`.
For a held assignment use `gladsheim work ROOM resume --at-reset`, enter
`resume at reset` under **8**, or use the same chat command. Check the
seat or step, client, model and start time (engine local time and UTC)
in the reply, `show`, the TUI or `!glad status`. Cancel with
`gladsheim resume ROOM --cancel`, **U**, `!glad resume cancel` or by pausing.
A question from a Mattermost thread is answered in that thread, unless the
thread has moved on to a new question or another room.

The same seat gets the same question and profile as a new turn. If the
question was yours, unstarted questions among participants give way. The rest
of an approved round can then continue. An assignment resumes the held
step within its approved budget and deadline. Both use one more turn.
If the room deadline is too early, use `extend` first. The engine checks
the budget, deadline and permissions again at start. Stopping or deciding
the room, a changed commit, profile or question, or an intervening answer
or pass cancels the request. Check the room for the reason.

After a restart the engine can start up to six hours late. Later it
cancels the request. A failed start or another refusal ends the attempt.
Restoring a backup clears scheduled continuations.

Gladsheim uses structured events from native clients. Claude supplies its
own warning level. For Codex, the room warns from 90% usage per reported
window and shows full usage at 100%. Five-hour and weekly windows are
separate. A client can omit these events. A quiet room tells you nothing
about the remaining account balance. `--json show` keeps notices on the
individual jobs in `limits` and lists current ones in `current_limits`.
Both fields are optional. A scheduled attempt appears in `continuation`.
After cancellation, `continuation_reason` explains why.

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

## Reuse roles and models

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
The `sources` directory and `[vm]` stay in the home configuration. If you close
the editor without a change, the project keeps using it. The engine checks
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
the composer and [shared Mattermost defaults](mattermost/setup.md#one-settings-file-for-the-terminal-and-chat).
The low-level `new`, `topic` and `chat` CLI commands keep their own flags
and never start native clients merely because profiles exist.

There is no required setup file. The built-in templates are
[Architecture, Idea workshop, Challenge a proposal, Requirements and rules and Diagnosis](../src/presets.toml).
Use `gladsheim new "Why does startup fail?" --template Diagnosis` for two
independent rankings of three to five possible causes. Each comes with a
prediction and the cheapest check that could disprove it. Establish the
cause before proposing a fix. The **Security** role checks access and data
exposure. **Documentation** checks the README, help and examples for drift.
For your own roles, questions and optional defaults, adapt
[examples/config.toml](../examples/config.toml) in your Gladsheim home as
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

## Reuse a group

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

## Review a change

Name the base and the reviewers get the changed files and the diff along
with the checkout. Claude has no shell in a review and could not ask Git for it.

```sh
gladsheim new "Can this lose data?" --repo . --base main
gladsheim new "Does this fix the crash?" --repo . --issue https://github.com/owner/repo/issues/12
```

The snapshot shows the last update time GitHub reports. Retrying with
`--send-id` reads the issue again. If the quoted text and the rest of the
request are unchanged, the engine returns the existing room.
Repeat `--issue URL` for more [quoted sources](sources.md#bring-an-existing-project-into-the-conversation).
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
removed before the output is shortened and counted apart from likely secrets. A failed test still starts the review. The room and
client time limits start after the test.

Pause or interrupt ends the test and pauses the room. Stop closes it.
If the worker or engine exits during the test, look for **Test did not
finish** in the paused room. Nothing retries automatically. Inspect the
room, resume it and start the ready turns to continue without another test.

This needs an owner permission with a test. The command
`gladsheim source allow NAME --profile PROFILE --profile REVIEWER -- COMMAND`
also grants assignment rights. Check the profiles and test permissions
before granting it. Only request tests whose output the room may see.
A [setup command](assignments.md#prepare-a-fresh-checkout) in the same
permission first installs dependencies in the separate copy.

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
In Mattermost use [the project preview](mattermost/projects.md#find-a-repository-and-ask-both-reviewers)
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
Each new `FINDING` line starts a separate point, even in a numbered list
or without a blank line before it.
Omit the location when none applies. Revealing the review turns
these paragraphs into [points](decisions.md#revisit-a-single-claim) with a number, which
you confirm, reject or defer. Two reviewers can report the same defect; it
then has two numbers. After the fix:

```sh
gladsheim revise "$REVIEW" --revision HEAD
gladsheim resolve "$NEW_REVIEW" 1 fixed "Covered by the restart test"
```

If the owner rejected points, `revise` first previews their count and
the question and rejection block for the new review. The preview masks likely
secrets and warns you. Approval shares the original text. Repeat with `--approve CODE` within
ten minutes. To get an unbiased review, preview with `--omit-rejected`
and keep that flag when approving. In the terminal use **Omit rejected
points** under **Review at a new revision**. The choice is part of the approval.

This block quotes the claim, place when known and reason for up to twelve
rejections, newest first, including those from earlier versions. Point
numbers can repeat between versions, so each entry names its review. A newer
point at the same path and line replaces an older rejection. Long fields are shortened. The block reports
how many points did not fit. Reviewers should name the earlier point and
bring new evidence to raise it again. Without rejections the review opens
as before.

After reveal a new finding at the same path and line as a rejected point
shows the earlier number and reason, even if the block was left out. If
the rejection is older than the previous version, it also names that review.
A missing path or line is marked **place not found in this commit**.
Points carried into a revised review are checked again at the new commit.
Gladsheim reads the pinned Git commit for up to two seconds per reveal.
Unchecked places and text without a place get no such mark. Both notes
leave the finding and its status intact.

Finish outstanding turns and accept or cancel any pending assignment before revising.
The new review keeps the previous roles and acceptance criteria. Earlier attachments stay behind.
It takes over every point that is still open, deferred or a
confirmed finding, shows its reviewers what changed since the last version
and asks them about each number. They receive the pinned statements, current
question and any criterion. Private supplements stay behind. Use
`revise --point N` to carry only that point into the new review. Later reviews
inherit the owner's question without the quoted claim. For a finding, the earlier assessment contains
only its paragraph. For `fixed`, the reviewed commit must
descend from the commit where the point was reported. If a rebase makes
that impossible to verify, use `deferred` to leave the point open.
A decision names what is still unresolved and keeps that list in its record.
It does not stop you from deciding.

## Move from review to discussion

After **r**, press **Enter** in the open thread or **m** and ask “Where do
you disagree, and what would change your mind?” By default both receive the opening
answers and earlier room exchanges, including questions addressed to one
participant. Use [F6](sources.md#limit-what-you-share) to narrow shared history.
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
  A fresh client receives the question, role instructions and excerpt.
  If a running session holds the selected seat, it answers instead and
  may remember earlier messages. Use **i** for an independent check. **F4** adds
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

## Ask both reviewers after reveal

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
`--order together`, `pair` starts both free seats immediately. If it submits
A and cannot start B, it shows the error and tells you to check both seats
with `gladsheim show "$REVIEW"`. A seat held by
a running session waits for that session. A report from a participant
leaves the pending round available to `pair`. In manual mode use
`prompt`, `start` and `answer` in the displayed order. Inspect `show` after
an interruption. If the first working copy fails its check, fix it and
retry `pair`. The second seat has no automatic start from that attempt.
Resuming a paused room continues approved turns in that room only.
Check `show` again before starting a turn by hand.

The engine keeps the approved order and profiles across restarts. It checks
the pause, stop, deadline and turns left before each start. A restart can
continue from a recorded answer. If a local check fails before reservation,
the next turn keeps its profile. After fixing the problem, pause and resume
the room or restart the engine. A claimed start is never repeated.

## Continue one reviewer's session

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
