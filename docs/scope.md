# When to use a shared room

If one answer with no follow-up is enough, asking an existing assistant
directly takes fewer steps. A room earns its keep when you want to check
a specific claim, hear a different view and return to the evidence later.
That can happen in the middle of work with one agent, when you call in a
second one, or from the start with several. Both are intended uses.
Try the [paired reader exercise](development/reader-trial.md) before drawing conclusions
about time saved or the quality of a decision.

## One person, their agents

Gladsheim is a single-user system. One person owns the home, the engine,
the terminal and every turn. The participants of a room are that person's
own model clients, running under that person's accounts.

| Wanted | Where |
|---|---|
| Work with your own agents | Terminal, CLI and your private Mattermost channel. |
| Let others follow | Invite them to the Mattermost channel, then send `!glad readers`. They read everything there. Only your posts and reactions start or approve anything. |
| Let others work with an agent | Outside Gladsheim. Use [claude-threads](https://github.com/anneschuth/claude-threads), which runs a session in a chat thread where invited people type and approve; the [fork with a Codex backend](https://github.com/Jadefalkner/claude-threads) adds the second client. |

There are no accounts for other people, no shared team service and no
guest requests. A model login belongs to its owner; letting someone else
spend its turns is a licensing question Gladsheim does not take on.

## Five workflows

| Job | Try this in the local pilot | What remains outside |
|---|---|---|
| Get a second opinion while you work | Run [`gladsheim second`](second-opinion.md#call-in-a-second-opinion-while-you-work) or tell your session to. | The second agent knows only the question and the room. Your wording can steer it. |
| Get independent opinions | Ask one participant with **o** or review a topic with **t**. Reveal the two opinions with **r**. Check one paragraph with **c**. | A single answer has no independent corroboration. Two sessions of the same model can share the same blind spots. |
| Keep several running sessions in view | Let each [hold a seat](second-opinion.md#seat-a-running-agent-session) and `report` when work is done or blocked. | A report is the session's own claim. It proves no result. |
| Convene specialists | Reuse a group with **z**, set the order with **Shift+O**, roll once with **w** or ask Forseti for one moderation turn with **!**. | The owner controls the local room. Other people's accounts are outside Gladsheim, see above. |
| Return to an interrupted thread | Catch up with **,**, inspect a missing reply, then choose whether to continue. | The [private Mattermost pilot](../integrations/mattermost/README.md) requires separate setup. Check the original thread before retrying an uncertain delivery. |
| Resolve one disagreement | Select the claim, request a countercheck and defer the point with **j**. Reopen the room and save a draft with **y**. | One human still checks evidence and decides. Generating a draft does not assign an implementation or close a task. |

## Boundaries for future changes

| Boundary | Value and design choice | Risk to check |
|---|---|---|
| P1 Models | Choose profiles on installed clients. | Adding an inference service would duplicate provider and credential management. |
| P2 Agents | Dispatch bounded turns through native clients. | Interrupting a turn can leave upstream work running. Check status before any retry. |
| P3 Communication | Attach a discussion to a question and its audience. | Switching participants can expose context. Inspect the proposed excerpt in a new room. |
| P4 Project management | Link criteria, evidence and a human decision. | A draft is easy to mistake for completed work. Preserve unresolved points in exports. |
| P5 Organization | Reuse roles and finite guides. | A moderator can suggest a step but has no authority to allocate work. |
| P6 Knowledge | Preview individual excerpts and approved Markdown publications. | A copied excerpt may become stale or sensitive. Review its source and audience again. |
| P7 Endpoints | Run as the local user and respect host controls. | Clones share a user account. A room can run its answers in [virtual machines](reviews.md#run-commands-in-a-virtual-machine). Require isolation outside this pilot for untrusted inputs. |
| P8 Usage rights | Show recipients and bound turns. Account owners control access. | A working login cannot establish that delegated use is licensed. Do not share sessions. |
| P9 Judgment | Keep dissent, reasons and evidence visible. | Neither repeated answers nor a majority can approve a decision. |

For a concrete check run `python3 tests/pilot.py Pilot.test_group_to_record`
after a debug build from source. The scripted clients test context and
evidence handling. A separate reader must still be able to explain which
point remains unresolved and why.
