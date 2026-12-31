# Assign the implementation and review

Start from a revealed Git review or [hand over unfinished work](second-opinion.md#hand-over-unfinished-work)
from a running session. The owner approves the plan and accepts the result
separately. For channel commands see [work in a thread](mattermost/projects.md#assign-work-in-a-thread).

**Contents**

- [Start from a Git review](#start-from-a-git-review)
- [Enable a local writer and a separate reviewer](#enable-a-local-writer-and-a-separate-reviewer)
- [Prepare a fresh checkout](#prepare-a-fresh-checkout)
- [Run the project test](#run-the-project-test)
- [Follow or pause an assignment](#follow-or-pause-an-assignment)
- [Correct and review again](#correct-and-review-again)
- [Answer a question](#answer-a-question)
- [Accept or decline the work](#accept-or-decline-the-work)
- [Take accepted work into your repository](#take-accepted-work-into-your-repository)
  - [Prepare the pull request](#prepare-the-pull-request)

## Start from a Git review

In a revealed Git review press **8**. In the original private Mattermost
thread use the same sentence after `!glad work`, or send it directly in
conversation mode. Each name takes the verb of its own clause, in any
order ("Codex implements, Claude reviews"). Without `!glad
work` a sentence counts only if it names Claude or Codex and is no
question, negated request or report of finished work ("Claude fixed it yesterday ...").
A verb after "not" or "nicht" assigns nothing.
With seat names (Lead, Second) use `!glad work`. If the roles are unclear
Gladsheim asks instead of guessing.

> Codex, implement the agreed feature. Claude, review it afterwards.

The plan uses the existing decision, Git revision, scope, acceptance criteria
and matching room profiles. The verbs propose the assignment.
Both direct fixes and decision assignments use the decision's acceptance
criteria, falling back to the review criteria. Switching a direct draft to
the decision also applies its scope unless you set your own.
Use `work REVIEW plan "Codex implement, Claude review" --template NAME`
to take criteria from a home template. `--criteria TEXT` takes precedence.
The preview shows the criteria. Edit them with `work REVIEW set criteria TEXT`.
Separate lines request individual verdicts for up to 20 criteria.
The terminal, `gladsheim work REVIEW status`, export and the acceptance
card show the latest attempt by reviewer. If an approved assignment is
held or cancelled, the export also names that state. A `pass` with a `not met`
criterion adds an owner note. It leaves acceptance available.

For a bug fix, add `--red-green` to `gladsheim work REVIEW plan` or to both
`delegate` calls. In the terminal enter `on` in the **Red-green** field.
In Mattermost start with `!glad fix red-green` or `!glad work red-green`.
The option is off by default. It needs a configured project test. Changing
it with `work REVIEW set red-green on` or `off` changes the approval stamp.
While the base is open the draft waits. Gladsheim checks for the test once you
choose it.

Check the direction before approving. To request a direct fix, prefix the
instruction with **+** in the terminal or use `!glad fix` in the thread.
If several decisions apply, choose only the reference, e.g. `reference p2`.
A point reference records the assessment version and a fingerprint of its
question, criterion, additional text and commit. The assignment includes the
claim, criterion and evidence. For a comparison it includes both statements
with their seats and the numbers the checker was sent. Additional text stays
in the room. The selected point must stay confirmed and unchanged through
acceptance. Confirming another point or recording the room decision does not
block the assignment. A direct task depends on no point or decision. Approved
work continues after an update that words the task differently. For a draft,
choose the reference again and check the new text before approval.
If the point and room commits differ,
the preview shows both. Choose a full commit as the base before approval.
The point commit needs a clean working copy in this room. The terminal
offers it only if that copy is still there and unchanged.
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
  You can also use a unique participant name. Capitalization does not matter.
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

## Enable a local writer and a separate reviewer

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
displayed handovers. One worker serves all rooms. Time starts at approval,
including time spent waiting for other assignments. Revoking or changing
the permission stops subsequent starts and acceptance of an older revision.
A pending rehearsal cannot become a native run. A `work-policy.json` in the home (fields `profiles`,
`required_reviewer`, optional `base`, `files`, `setup`, `test`, `test_minutes`,
`gjallarhorn`)
still overrides the project permission for every project in that home.
It accepts the same rules as a list of strings, for example
`"review_files": ["core=codex:gpt-6.3-astra:high"]`. Changing a rule
invalidates approval.

The writer works in a new private Git clone without remote: Claude with
Read, Edit, Write, Glob, Grep and a [sandboxed shell](#what-the-writer-can-run),
Codex in its `workspace-write` sandbox, which must report no network access and no
writable roots outside the clone. It must not commit. The writer returns
one nonempty summary or a question for the owner. Each reply must contain
exactly one JSON object valid for that role. A sentence or code fence around
it is fine. A malformed object, a repeated field, a missing reply or an
ambiguous reply holds the assignment. So does a verdict inside a list, or next
to an unclosed bracket or a second verdict.
Gladsheim saves allowed edits before a question in the private working copy.
The next writer continues there. Tests and review wait for a finished change.
On success Gladsheim removes ignored build output. It checks that the
clone's Git settings
(config, info, hooks, HEAD) are unchanged, stages all changes and refuses
dotfiles, files in dot directories, agent instruction files (`CLAUDE.md`,
`AGENTS.md` and variants) or anything outside `files`, links and
submodules, including their deletion. It checks for unresolved conflict blocks, commits locally and
runs the owner's test command in that clone with the time limit. If a
correction undoes the whole change or changes nothing, the assignment holds without a test or
review. CRLF,
trailing spaces and heading underlines are allowed. Files that Git would
only normalize stay out of the change if their bytes still match the commit.

The default scope allows only text files. Gladsheim refuses additions,
changes and deletions that Git marks as binary. To allow binary changes,
set a scope that covers them before approval.

The diff marks binary files and shows replacement characters for invalid
UTF-8 in text files. Git keeps the original bytes.

## What the writer can run

Both clients can run commands and see the result before they answer. Neither
has network access. Your home directory stays hidden, `.git` is read-only and
only the private clone and a temporary folder are writable.

Codex brings its own sandbox. For Claude, Gladsheim switches on the
[sandbox of Claude Code](https://code.claude.com/docs/en/sandboxing). It needs
an engine on Linux with `bwrap` (bubblewrap) and `socat` and Claude Code
2.1.345 or later. If something is missing, Claude writes with its file tools
only and has no shell. The same holds if an administrator manages Claude Code
through `/etc/claude-code`. `gladsheim doctor --clients` says what is missing.

Claude's shell can read system folders such as `/usr` and `/etc`. All other
top-level folders, including `/tmp`, `/var` and `/srv`, stay hidden. Tools
that keep their packages in your home do not find them there. The
[project test](#run-the-project-test) still decides, whatever the writer ran
before.

### Check commands and edits with Gjallarhorn

[Gjallarhorn](https://github.com/gyllir/gjallarhorn) compares each command and
edit with your own rules before it happens. Add its configuration to the
permission of a project. It is off by default.

```sh
gladsheim source allow app \
  --profile codex:YOUR_MODEL:high --profile claude:sonnet:high \
  --gjallarhorn ~/.config/gjallarhorn/device.toml -- npm test
```

`gjallarhorn` must be on the engine's `PATH`. Its `mode` decides what a rule
does: `observe` only records, `advise` stops what a rule denies and `enforce`
also stops everything without a rule. The check covers the shell and file edits
of Claude and the shell and patches of Codex, in the writer's turn only.
Reviewers, setup and project test run without it. Gjallarhorn reads its rules
before each command, so a change applies at once and needs no new approval.

If the configuration or a rule is invalid, the assignment holds before the
writer starts and costs no call. Codex must also confirm that it trusts this
hook and that no other hook would run. If it does not, the assignment holds
before the prompt, but the call counts. The rules complement the sandbox. A
command they miss still has no network and no way into your home.

## Prepare a fresh checkout

A private checkout holds only what Git tracks. If the project test needs
installed dependencies, add a setup command to the same permission:

```sh
gladsheim source allow app \
  --profile codex:YOUR_MODEL:high --profile claude:sonnet:high \
  --test-read ~/.npm/_cacache \
  --setup "npm ci --offline --cache $HOME/.npm" -- npm test
```

Separate the arguments with spaces. Quotes inside the command are refused
and no shell reads it. Put longer steps in a script in the repository. A
`work-policy.json` takes the arguments as a list in `setup`. Changing the
command invalidates an approval just like changing the test.

The setup runs before the writer starts and before every project test: on
the base, on the writer's commit, for red-green and for a review with
`--test`. Gladsheim removes ignored files before it commits, so the
writer's checkout is prepared again for the test. This also picks up
dependencies the writer changed. Reviewers only read and get no setup.

It has the rights and the environment of the [project test](#run-the-project-test)
and its own run of `--test-minutes`. That decides what works:

- **In the sandbox there is no network.** The setup can only install from a
  cache that `--test-read` makes readable, as npm does above. The home is
  hidden and `HOME` is `/tmp`. A permitted path from your home also appears
  there, so tools find `~/.cargo/registry` or `~/.npm/_cacache` in the usual
  place, read-only. The default cache of
  uv cannot be made readable, so `uv sync` needs `--unsandboxed-test`.
- **With `--unsandboxed-test`** setup and test both have network and the
  owner's account. macOS and Windows hosts need this option for both. On
  Windows name the program with its extension, such as `npm.cmd`.
- Only files inside the checkout remain for the test. `HOME` and the temp
  directory are new for each command. A Python that uv downloads there is
  gone when the test starts.

The setup may only create files that Git ignores, such as `node_modules`
or `.venv`. If it changes a tracked file, for example a lockfile, or leaves
other new files, it counts as failed and the message names them. Use a
command that keeps the lockfile, such as `npm ci` or `uv sync --locked`.

A failed setup is no failed project test and uses no correction. The
assignment holds and shows the reason and the end of the output under
**8**. Before a writer starts it costs no call. In a review with `--test`
the reviewers learn that the setup failed and the review goes on. Stopping
ends a running setup. Pausing ends it too until the writer's call starts, and
resume runs it again. On the writer's commit, setup and test run to their end
and the pause holds the next step.

## Run the project test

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
  A test that changes tracked files there counts as this too.

The record keeps the result and output tail for each attempt.

**The project test runs code the model wrote** (tests, build scripts,
package hooks). On Linux it runs under bubblewrap without network access.
It can read `/nix`, `/usr`, `/bin`, `/lib`, `/lib64` and selected paths in
`/etc` such as certificates and system account lists. For a toolchain
under `/opt`, grant access to its directory, for example with
`--test-read /opt/go`. The home directory, `/srv`, service sockets under `/run`
and the Nix daemon socket stay hidden. The test gets a private `/tmp`
and only `PATH`, `LANG`, `LC_ALL`, `TZ` and `TERM` from the environment.
It can write to the clone, with `.git` read-only.

A dependency cache can be made readable with
`--test-read PATH` (repeatable, e.g. `~/.cargo/registry`); the test must
then run offline (`cargo test --offline`). A path in the home outside the
known caches is refused if anything inside is hidden (`.env`, `.git`). Without
`bwrap` on the engine host the test is refused, unless the owner passes
`--unsandboxed-test` to `source allow`; then it runs with network and the
owner's account, still with the minimal environment, and the test summary
says *unsandboxed*. Ignored files the writer left behind are removed before the
commit. The record (`dropped_ignored`) has up to 50 entries and counts the
others, including what the setup created. A fully ignored folder is one entry. Build output is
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

## Follow or pause an assignment

Closing the TUI leaves the engine running. Open the same room and press
**8** for details, the diff and controls. In the thread use `!glad work`,
`!glad work pause`, `!glad work resume` or `!glad work stop`. These three
controls ignore capitalization. Pause takes effect before the next handover.
It interrupts a running base test. Resume requires an engine started with
`--enable-native`. It restarts an interrupted base test and keeps the original
deadline. Pausing an open room delays queued handovers until the room resumes.
Stopping cannot recall a remote request.
If a [usage limit](reviews.md#provider-limits) holds a step, use
`gladsheim work REVIEW resume --at-reset` for one more call after reset.
A writer then starts again from the last recorded version, without the edits
of the interrupted call.
Use `gladsheim work REVIEW resume --cancel` to cancel the scheduled call.
If sign-in fails before the client receives the prompt, status shows the
cause and the assignment stays on hold. If the database is busy when a
step finishes, the worker waits to save the usage counts and the result
without repeating the call.
A missing receipt requires investigation. Inspect the retained checkout
under `implementations/` using the path in `gladsheim work REVIEW status`.
Copy it separately when moving a home. A cancelled assignment keeps its
registered working copies. The engine refuses shutdown until the active
step finishes, including cleanup of a cancelled base test.

In a linked room the bridge mentions you in the assignment thread when
the assignment is complete, held or uncertain. This also applies to an
assignment started with `gladsheim work`. The notice shows the short task,
writer, required reviewers and verdicts, project test and next step.
Use `!glad work` for details. Corrections in progress, pauses, acceptance
and cancellation send no notice.

## Correct and review again

A **fix** verdict sends the finding and its commit back to the original
writer. The writer uses the same checkout. A new review receives a fresh
copy of the revised commit, the full diff from the approved base, the
previous finding and the new test result. Gladsheim checks the policy,
roles, time and budget before each start. The default allows one correction
and four total calls. More corrections raise the calls to match, up to eight.
With file rules the preview budgets one writer and
every possible distinct reviewer for each attempt, up to 40 calls with
three corrections. Set **fixes** to zero for one attempt. A custom **budget**
is a hard limit. A correction requires at least two calls left. If the
tested candidate needs more reviews than fit, the assignment stops before
the first review. The first **fix** ends that attempt. After a correction,
Gladsheim matches the files again and starts all required reviews afresh.
Changed rights or a failed file check leave the assignment with its owner.

## Answer a question

A writer or reviewer can ask the owner a question. The assignment stays
`held` with `awaiting_answer` set. Read the question under **8**, press
**Enter** and type `answer TEXT`. In the original thread use
`!glad work answer Text`. From the command line use
`gladsheim work ROOM answer "Your answer"`. For scripts, pass
`--expected STAMP` with `result.answer_stamp` from `work ROOM status`.
Each question accepts one answer. The history and export keep both.

The same role and profile get the question and answer in a fresh call.
The writer keeps earlier answers to writer questions. Reviewers see all
answered questions as requirements within the approved scope.
It costs one approved call. Gladsheim refuses if too few calls remain
to finish. The status then says so and offers no answer. It adds the time spent waiting for the owner to the deadline.
Pausing an open room delays the next assignment step until the room
resumes. A running step can finish. An ordinary pause adds no time.
The approved scope, files, profiles and permissions still apply. Assignments from older builds keep their original
rules for questions and failed tests.

For a `question` verdict, the reviewer gives a `reason`. For `requirements`,
answer the requirement. For `permission`, clarify what the current permission
allows. To extend it, stop and approve a new plan. For `environment`,
repair the environment and answer or start again. Read the question for
`other`. Missing or unknown reasons count as `other`.

## Accept or decline the work

Each reviewer returns a JSON `coverage` string with the same `CHECKED:`
and `NOT CHECKED:` lines. The result shows these next to the verdict.
Older results and missing coverage do not prevent acceptance.
See [review a change](reviews.md#review-a-change) for the two lines.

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
and `*.spec.*`. It flags new skip markers. In Rust files only `#[ignore]`
counts, with or without a reason. Reviewers get the same list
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

## Take accepted work into your repository

After acceptance, open **8** again and type **adopt**. Gladsheim offers your
registered checkout, a branch name, an author and a commit message, shows a
preview and creates the branch after you confirm. Your files, your other
branches and every remote stay as they are. Nothing is merged or pushed.

```sh
gladsheim adopt branch "$REVIEW"                    # preview, ends with the next command
gladsheim adopt branch "$REVIEW" --source app --branch accepted-1a2b3c4d --approve CODE
gladsheim adopt branch "$REVIEW" --author "Ada Example <ada@example.org>" --message "fix: keep the last line"
gladsheim adopt handover "$REVIEW"                  # push and pull request commands to run yourself
```

The branch gets one new commit. Its author and committer default to
`user.name` and `user.email` of your checkout, its message to the first line
of the assignment. The approval code covers both. If the checkout has no Git
identity, the preview stops and says how to set one.

The preview masks likely secrets in the acceptance reason and warns you about them.
The original reason stays in the assignment record.
The preview names the new commit and the reviewed commit. Both have the same
tree ID, so the content is the same down to the last byte. The parent is the
commit the reviewed work started from. Corrections during the review do not
appear as commits of their own. To check it yourself, compare
`git rev-parse BRANCH^{tree}` with the tree ID in the preview. `gladsheim work
"$REVIEW" status` keeps naming both commits.

### Prepare the pull request

The pull request includes the criteria, project test and result, red-green
result if requested, each required review and its coverage, the correction
count, short questions and owner answers, and the acceptance reason when
available. Only the accepted assignment supplies this evidence.
After you quarantine the writer checkout or its evidence expires, you can
still prepare a handover for a recorded adoption if the project branch
still points to its commit.
The handover masks likely secrets, room IDs, IPv4 addresses, file URLs
and common local paths in the pull request title and body.
It hides the entire fetch or push address if it detects a secret in it.
The suggested push disables automatic tag following.
If the push would also publish earlier commits that the target branch lacks,
the command for reading the changes includes them and says how many. It
compares with the state of the last fetch.
Check the warning and edit the text before running the command.

In the work thread use `!glad work adopt` and `!glad work handover`. If the
target branch moved on, the preview names the conflicting files and a safe
way to resolve them. The resolved commit is a new revision and needs its own
review. Details: [Git handover](development/git-handover.md).
