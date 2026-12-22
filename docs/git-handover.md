# Git handover: branch switch, adoption, push plan

Contract between the core and its surfaces (CLI, terminal UI, private
Mattermost thread). The core decides, previews and acts. A surface collects
the request, shows the preview unchanged and returns the owner's approval.

**Status:** wired to all three surfaces. Each calls the same core entry and
adds input and display only.

| Operation | Core entry | What it changes |
|---|---|---|
| Switch a downloaded source to another branch | `sources::run` with `Op::Switch` | Gladsheim's own copy and its entry |
| Adopt accepted work as a new branch | `adopt::run` with `Op::Branch` | One new branch in a registered local checkout, one record in the engine |
| Prepare push and pull request | `adopt::run` with `Op::Handover` | Nothing. Returns commands for a person |

| Operation | CLI | Terminal UI | Mattermost |
|---|---|---|---|
| Switch | `gladsheim source switch NAME BRANCH` | **Manage repositories**, the source, **Switch branch** | `!glad repo switch NAME BRANCH` |
| Adopt | `gladsheim adopt branch ROOM` | **8** on accepted work, `adopt` | `!glad work adopt` in the work thread |
| Handover | `gladsheim adopt handover ROOM` | **8** on accepted work, `handover` | `!glad work handover` in the work thread |

```sh
gladsheim source switch app next                 # preview with CODE
gladsheim source switch app next --approve CODE
gladsheim adopt branch ROOM                      # preview with CODE and the full next command
gladsheim adopt branch ROOM --source app --branch accepted-1a2b3c4d --approve CODE
gladsheim adopt handover ROOM
```

Git runs in the owner's process, as argument lists without a shell. The engine
stores entries and records (`Action::SourceRecord` with `Kind::Switch`,
`Action::Adopt`) and refuses anything but the owner: an agent job cannot call
them, and `run` refuses when `GLADSHEIM_JOB` is set.

## Preview and approval

Every changing operation takes two calls with the same arguments.

1. Without `approve`: the core checks everything, changes nothing and returns
   `preview` with `summary`, the facts behind it and `approval`.
2. With `approve` set to that code: the core checks everything again. If the
   result differs from the preview, it refuses with "Preview again".

Rules for every surface:

- **Show `summary` and, for adoption, `steps` unchanged.** They are the
  wording the owner approves. A surface derives no rules of its own from the
  other fields, shortens nothing and adds no assessment. The structured fields
  exist for layout, such as a table of files.
- **Nothing approvable is shortened.** The terminal UI scrolls the whole
  text. Mattermost posts it complete in a code block, so mentions and
  Markdown in it stay as written and trigger nothing. A text that does not
  fit one post (3400 characters with its frame) or contains a code fence
  gets no card and no stored approval: the thread says so and names the
  command that shows all of it on the host, such as
  `gladsheim adopt branch ROOM --source app --branch topic`. The same holds
  for the handover commands and the steps after an adoption.
- **The code is no secret.** It is a deterministic digest of the previewed
  content: it proves that the content is unchanged, never who approves.
  Anyone who sees the preview can compute or copy it. The surface binds the
  approval to the owner:
  - CLI and terminal UI run as the owner on the host. Repeating the command
    with `--approve CODE`, or confirming the shown preview, is the approval.
  - Mattermost accepts the approval only from the owner's own account, and
    only as ✅ on the preview card the bridge posted, unedited, in the thread
    it was posted to, within ten minutes. Adoption is offered only in the
    thread of that work. For the deadline and single use the bridge wraps
    the request in an engine approval (`approvals::Op::Grant` with the
    thread as scope and the previewed command with its code as binding,
    `Redeem` on ✅). A newer preview in the same thread replaces the grant,
    so the older card is void. Readers of a channel cannot approve.
- **One approval, one operation.** Accepting work, adopting it and preparing
  the handover are three separate requests. None implies the next, and no
  surface chains them.
- A refused approval changes nothing. The surface shows the error text and
  offers a new preview. It does not retry by itself.

## Switch a downloaded source to another branch

`Op::Switch { name, branch, approve }`, for sources added with `source add`.
A registered local checkout is only read: the owner switches it in their own
checkout and runs `source update`. This records both the branch and the
commit, even if only the branch changed.

The preview holds `from`, `branch`, `current`, `revision` (the remote commit
of the new branch), `pinned`, `effective` (what new conversations will use),
`work`, `path`, `summary` and `approval`.

Guarantees:

- The code covers the whole stored entry and the remote commit. A new remote
  commit, a changed pin or a changed work permission makes the preview
  invalid. The fetched commit is compared with the previewed one again.
- A copy with local edits, own commits, extra branches, tags, a stash,
  other local references, untracked or ignored files stays untouched.
  This check also applies before removal.
- The engine accepts a switch only if nothing but `branch` and `head`
  differs. Pin and work permission stay as they are.
- The copy keeps its folder, so earlier conversations still find their
  source. Their commits and the pinned commit stay reachable through
  `refs/gladsheim/kept/*`.
- If the engine refuses the entry, the copy returns to the recorded branch.
  If the process ends before the engine answers, the next `update` or
  `switch` returns it first.

Limits a surface must not hide:

- The preview states that the pin stays. Whether the pinned commit is part of
  the new branch is known only after the fetch and comes with the result as
  `pin_on_branch`. Show it then.
- `refs/gladsheim/kept/*` grow with every switch. Nothing removes them yet.

## Adopt accepted work as a new branch

`Op::Branch { id, revision, source, branch, onto, ticket, approve }`.

- `id`: the room. `ticket` selects an earlier accepted assignment of it.
  Terminal UI and Mattermost always pass the ticket of the work on screen.
- `revision`: the accepted commit in full. Left out, it is the commit the
  owner accepted for this assignment. Any other value is refused.
- `source`: a checkout registered with `source local`. Gladsheim's own
  copies are refused, because they only mirror their remote. Left out, the
  core takes the only registered checkout that contains the commit the work
  started from. With none or several it refuses and names them.
- `branch`: the new branch, by default `accepted-` and the first eight
  characters of the commit. `onto`: the branch the work is meant for, by
  default the one checked out in that project.

Nobody has to remember a commit or a path: the preview states every value
the core filled in, and its `next` is the full command with these values and
the code. `Op::Offer { id, ticket }` returns the same known data without a
preview (`revision`, `base`, `task`, fitting `sources`, suggested `branch`,
`adopted`), so a form can show it before the owner decides. The approval
covers the values of the preview, however they were chosen.

The preview holds `revision`, `base`, `source`, `path`, `branch`, `onto`,
`tip`, `state`, `behind`, `commits`, `files` with `files_total`,
`conflicts` with `conflicts_total`, `exists`, `resolve`, `steps`, `summary`
and `approval`. Lists end after 50 paths; the totals are exact.

`state` relates the accepted commit to `onto`:

| `state` | Meaning | `steps` add |
|---|---|---|
| `current` | The target has nothing the commit lacks | It can be taken as a fast-forward |
| `advanced` | The target moved on, a trial merge is clean | The merged result is a new, unreviewed revision. Run the project test |
| `conflict` | The target moved on, a trial merge conflicts | The files, a worktree of its own for the resolution, and the way to a new review |

Guarantees:

- Only the accepted commit of an unchanged assignment is adopted. Another
  commit, a short hash or `HEAD` is refused, in the owner's process and again
  in the engine. A retained checkout that changed after acceptance is refused.
- The project must contain the commit the assignment started from.
  The registered path must still be the root of that checkout at approval.
- Approval copies the commit and creates the branch only if it does not
  exist. HEAD, index, files, other branches and remotes of the project are
  not touched, and none of its hooks run. Nothing is merged or pushed.
- The trial merge runs in a throwaway repository. The preview writes nothing
  into the project.
- The code covers assignment, commit, project path, branch, `onto`, its
  current commit, `state` and the conflicts. If the target moves after the
  preview, the approval is void.
- In every state approval creates the same thing: a branch at the accepted
  commit. A merged, rebased or resolved commit is a new revision. No earlier
  acceptance covers it; `steps` name the way to a new review.
- The conflict steps keep the resolution out of the checkout in use: they
  name a free branch and a folder next to it (`resolve`) for
  `git worktree add`.

Lost engine answer: if the engine is unreachable after the branch exists,
the branch stays and the error says so. The next preview then shows
`exists: true` and a first step saying that approval only adds the record.
A branch of that name at any other commit is never accepted or moved. If the
engine answers and refuses the record, the branch made by this call is
removed again. The copied objects stay unreferenced in the project until its
own Git cleanup.

The record appears in `work status` ("Adopted as branch …") and under
`adopted` in `work history`.

## Prepare push and pull request

`Op::Handover { id, source, branch, remote, ticket }`. Explicit and separate:
no surface shows it as a consequence of an adoption, the owner asks for it.
Without `source` and `branch` it is the branch adopted last from this work.

The core reads the project's settings and contacts no remote. It refuses if
the branch was not adopted from this work or no longer names the accepted
commit. It returns `handover` with:

- `cwd`: where a person runs the commands.
- `commands`: each with `purpose`, `argv` and `text`. `text` is the `argv`
  quoted for a POSIX shell; show it for copying and never rebuild it.
  1. Print the branch commit, to compare with `revision`.
  2. Read what would be published.
  3. Push the accepted commit by ID to the named branch with `--force-with-lease=refs/heads/BRANCH:`. It creates the
     remote branch and is refused if the remote already has a branch of that
     name, also for a fast-forward. Present only if the remote is configured.
  4. `gh pr create`, only for a GitHub remote and a known target branch.
- `pull_request`: `title`, `body`, `base`, `head` for other forges.
- `missing`: what is absent, such as an unknown remote.
- `url`: the remote URL, or null if it contains a password or token.
- `note`: the statement that Gladsheim ran nothing.
- `summary`: `note`, every command with its purpose and `missing` as one
  text.

Surfaces show `summary` unchanged, or `note`, `missing` and the commands.
They run none of them, in no mode, and offer no button that does.

## Requirements and limits

- Git 2.38 or newer for the trial merge. Older versions end with an error
  that names the version.
- `Action::Adopt` stays hidden from the command line (`#[command(skip)]`):
  it is the engine side of `gladsheim adopt`. It is part of the
  trusted-client check. The protocol number stays at 16: an engine of that
  protocol built before this change refuses the request as unknown. Restart
  the engine after the update; raise the number with the next protocol
  change.
- In a thread, `!glad work adopt` and `!glad work handover` are always these
  commands and never an assignment text. That also holds with an option, a
  surplus word, one mistyped letter in a short message, another thread or
  work that is not accepted yet: the answer names the right form and starts
  nothing. An assignment that begins with one of the two words needs
  another first word.
- Mattermost offers no `onto`. Choose another target branch in the terminal
  or on the command line.
- The terminal UI and Mattermost prepare the handover for the remote
  `origin`. Name another with `gladsheim adopt handover ROOM --remote NAME`.
- Tests, all with local Git fixtures: `sources::tests::switch_*`,
  `sources::tests::failed_or_interrupted_switch_*` and `adopt::tests` for the
  core; `test_switch_branch_in_manage_repositories` and
  `test_adopt_accepted_work_from_the_work_view` in `tests/pilot.py` for CLI
  and terminal UI; `test_repo_management`,
  `test_accepted_work_becomes_a_branch` (wording, overlong previews,
  mistyped commands) and `test_thread_card_creates_the_branch` (real engine
  up to the local branch) in `integrations/mattermost/check.py` for the
  simulated channel.
