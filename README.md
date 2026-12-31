# Gladsheim

**Ask your agents in one room. Keep the record behind your decision.**

Gladsheim is for one person working with coding agents in a terminal
or a private Mattermost channel.

There are two ways to use Gladsheim. Both are complete, and both lead to
the same kind of room.

**Work with one agent and call in another when you need it.** You have
spent an hour on a problem with Claude. Now you want Codex to challenge one
assumption. [Ask with one command](docs/second-opinion.md#call-in-a-second-opinion-while-you-work) or tell
your session to do it. It keeps its context and tools, and nobody carries a
transcript between terminals.

**Put a question to several agents from the start.** Open a discussion or
reuse a [saved group](docs/reviews.md#reuse-a-group). For opinions formed without sight of
each other, start a [review](docs/rooms.md#choose-the-conversation) with fresh clients.
Gladsheim holds the answers until you reveal them.

Either way you can discuss the disagreement, ask for a check and record
what you decided, why and what remains open. Come back tomorrow to the
same question.

![Terminal room with one question, two differing answers from Claude and Codex and a follow-up being typed](docs/screenshots/conversation.png)

*Manual room with scripted replies. The two seats answered in turn, so the
second reply can refer to the first.*

One person owns the engine, its local data and the model accounts.
A room has one to eight seats. Two seats can use the same model.
Gladsheim handles turn order and records decisions without a model of its own.

[Install](#install) · [Try a review](#try-one-disagreement) · [Ask for a second opinion](#ask-for-a-second-opinion)
· [Choose where to work](#choose-where-to-work) · [Trust and data](#trust-and-data)
· [Guide](#guide) · [Developer checks](#developer-checks) · [Inspired by](#inspired-by) · [License and credit](#license-and-credit)

## Install

[Download a release](docs/install.md#start-from-a-pilot-zip) for Linux, macOS or Windows,
[use the Nix flake](docs/install.md#use-nix) or build from source.
For a source build, use Rust 1.89 or later, a C compiler, Git 2.45 or later
and Python 3.11 or later. On Linux or macOS run

```sh
git clone https://github.com/gyllir/gladsheim && cd gladsheim
cargo build --locked
export PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH"
python3 scripts/demo.py --tui
```

The [offline demo](docs/install.md#try-it-offline) uses scripted replies and a temporary home.
It needs no account. On Windows see the [PowerShell instructions](docs/install.md#windows-11-with-powershell).

## Try one disagreement

The [offline demo](docs/install.md#try-it-offline) asks whether this check rejects a job
when the last turn has already been spent.

```python
def allowed(remaining):
    return remaining >= 0
```

One reviewer says zero passes. The other says negative balances are rejected.
Both observations are true. Only one answers the question. In the source build,
run `python3 scripts/demo.py --tui` after building. Press **r** to
reveal the answers, **b** to ask the second reviewer to evaluate zero, then
**f** to record the proposed fix or **d** to defer. The demo changes no code.

To try a conversation with signed-in clients, open the [terminal room](docs/rooms.md#start-the-engine)
with `gladsheim room --enable-native`. Press **g** and ask “What happens at
zero remaining turns?” Check the profiles and shared material with **F6**
before sending.

| Before reveal | After reveal |
|---|---|
| [![Offline demo with both answers hidden until reveal](docs/screenshots/review-hidden.png)](docs/screenshots/review-hidden.png) | [![Offline demo after reveal: one reviewer discusses zero, the other negative balances](docs/screenshots/review-revealed.png)](docs/screenshots/review-revealed.png) |

For a real Git review in Mattermost, replace NAME with an approved project
and send `!glad source NAME Does the quota reject zero?`. Check the commit
on the card, approve it and use `!glad reveal` in the thread. Ask
`!glad b What does allowed(0) return?` there. [Record the outcome](docs/mattermost/use.md#record-the-outcome-in-a-private-thread)
or [prepare an implementation and review](docs/assignments.md#assign-the-implementation-and-review).
You authorize work separately and control the final integration.

[Reuse a group](docs/reviews.md#reuse-a-group) · [Ask Forseti](docs/moderation.md#ask-forseti-who-should-join) ·
[Use a vault](docs/sources.md#use-a-markdown-knowledge-base) · [Draft a decision](docs/decisions.md#draft-a-decision-from-selected-points) ·
[Trace a ticket](docs/data.md#start-with-one-ticket) · [Back up and restore](docs/maintenance.md#back-up-and-restore-locally) ·
[Check the verification log](docs/development/verification.md)

## Ask for a second opinion

Real answers need [Claude Code](https://code.claude.com/docs/en/setup) or
[Codex CLI](https://github.com/openai/codex), signed in with your own account. Run
`gladsheim setup` once to choose their models. Then use the running native engine or
start `gladsheim engine --enable-native` in a separate terminal. Use the same account and `GLADSHEIM_HOME` as your
running session. Check [what you share](docs/sources.md#limit-what-you-share) first.

Tell the session you work in, for example Claude Code: “Get a second
opinion from Codex.” With the [operations skill](skills/gladsheim-ops/SKILL.md)
installed it writes the question, shows you what would be sent and to whom,
and brings the answer back once you agree. By hand it is the same command.

```sh
gladsheim second "Can a job start at zero remaining turns?" --client codex
gladsheim second "Can a job start at zero remaining turns?" --client codex --approve CODE
```

The first call sends nothing. Check the recipient and the material.
Only if you agree, replace `CODE` with the preview code and run the second
command. The answer comes back to your session. See [second opinion](docs/second-opinion.md#call-in-a-second-opinion-while-you-work)
to include a commit or ask a follow-up.

## Choose where to work

The room keeps the shared history. Each running session keeps its own
context and tools. [See what leaves the machine](docs/data.md#what-leaves-the-machine).
A discussion that starts in the terminal can continue in the Mattermost
thread of the same room.

| How you work | Where to start |
|---|---|
| Everything on one computer | [Open the terminal room](docs/rooms.md#work-in-a-local-room) on Linux or macOS. See [Windows 11 trial instructions](docs/install.md#windows-11-with-powershell). Press **o** to ask one participant, **g** to chat or **n** to review code. No chat server required. |
| You work with one agent and want a second opinion now | [Ask another agent with one command](docs/second-opinion.md#call-in-a-second-opinion-while-you-work) or let your session do it. The answer comes back to where you work. |
| Two agent sessions already know the project | [Give each a seat](docs/second-opinion.md#seat-a-running-agent-session) using the CLI. They keep their individual context and tools. Only what they contribute enters the shared discussion. |
| Mattermost is your only interface | [Set up the bridge once](docs/mattermost/setup.md#configure-on-a-linux-host-with-user-systemd) on a Linux host. Run the conversation from a private channel without opening the terminal UI. Start with `!glad help`. |
| The engine runs on another machine | [Open the room through herdr](docs/rooms.md#work-with-an-engine-on-another-machine). It stays open on the host when you disconnect. |
| Start locally and continue in chat | [Link the discussion](docs/mattermost/use.md#continue-a-terminal-discussion-on-mobile) with **Shift+M** on the bridge host. Preview the history before posting it. Both interfaces use the same engine home. |

Rooms live where the engine runs. An always-on host keeps them available
from every device, together with the Mattermost bridge if you use one.

**Recommended for the terminal room: [herdr](https://herdr.dev/tui/) with a
remote machine.** herdr is a terminal workspace manager for coding agents.
Its interface runs on your device, while the room runs in a pane on the
host. The room stays open when you close the laptop, and it sits next to the
agent sessions you run there. Save the host once, then open it in herdr's
sidebar.

Follow the [remote terminal instructions](docs/rooms.md#work-with-an-engine-on-another-machine)
to connect over SSH or ask for a second opinion through the same host.

## Trust and data

This development build is for trusted test inputs. Try the scripted demo
before enabling real clients. A **manual** engine starts no models.
**Native** mode can send prompts and project material through the signed-in
clients on the engine host. Other people invited to the private channel
can [read its history](docs/mattermost/setup.md#let-others-read-along).
Only the owner can direct the agents through the bridge.

Agents may run your project's tests in a [disposable virtual machine](docs/reviews.md#run-commands-in-a-virtual-machine)
if you switch that on for a room. This needs Docker Sandboxes. Everything
else works without it.

The OS account is the trust boundary. Keep the home private.
Gladsheim stores room data in plaintext. Read [what leaves the machine](docs/data.md#what-leaves-the-machine)
and the [limits on access](docs/maintenance.md#trust-and-data) before sharing project material.

## Guide

- [Installation](docs/install.md) covers the pilot ZIP, source builds, offline demo and Windows checks.
- [Rooms](docs/rooms.md) shows how to start a conversation, use the keys and return to a room.
- [Sources and notes](docs/sources.md) covers project files, excerpts, context previews and notebook permissions.
- [Reviews](docs/reviews.md) covers councils, fresh clients, groups, templates, independent Git reviews and tests in virtual machines.
- [Moderation](docs/moderation.md) explains Forseti, independent turns, guides and approved rounds.
- [Points and decisions](docs/decisions.md) covers evidence, verdicts, the tally, reader copies and follow-up rooms.
- [Second opinions](docs/second-opinion.md) shows how to ask from a running session, hold a seat or hand over work.
- [Assignments](docs/assignments.md) covers work permission, review, acceptance, adoption and pull request text.
- [Maintenance](docs/maintenance.md) covers recovery, backups, retention and troubleshooting.
- [Updates](docs/update.md) explains how to verify a build, rehearse an upgrade and roll back.
- [Data](docs/data.md) traces a question from the keyboard to the decision and explains what survives.
- [Mattermost setup](docs/mattermost/setup.md) connects a private channel to the engine on a Linux host.
- [Mattermost use](docs/mattermost/use.md) covers questions, rounds, decisions and switching devices.
- [Mattermost projects](docs/mattermost/projects.md) covers repositories, reviews and assignments in a thread.
- [Scope](docs/scope.md) explains who can take part and when a shared room helps.
- [Glossary](GLOSSARY.md) defines the terms used in the terminal, CLI and bridge.
- [Example decision](docs/examples/quota-decision.md) shows the Markdown export of a review.
- [Skills](skills/gladsheim-ops/SKILL.md) cover local operations and [assigned reviews](skills/gladsheim-review/SKILL.md).
- [Development](docs/development/README.md) collects verification logs, the reader trial, surface parity and [design records](docs/development/adr/).

## Developer checks

Run `bash scripts/check.sh` with Rust, Clippy, rustfmt, a C compiler, Git
and Python 3 available. The script uses a separate Cargo target directory
by default. Keep the compiler and Clippy from the same package set.
With Nix the complete check runs with

```sh
nix develop -c bash scripts/check.sh
```

The optional Atuin check uses temporary configuration and test messages.
The suite uses executable fixtures for model traffic and never executes
the signed-in native probe. Run that separately as described in the log.

See the [verification log](docs/development/verification.md) for the native probe and
[private local packages](docs/install.md#private-local-packages) for the ZIP checks.

## Inspired by

Several ideas in Gladsheim come from other projects. Thank you to their authors.

- [Council](https://github.com/chaseai-yt/council) for calling in another
  agent from a running session and for reviews that state each finding's
  evidence and what was covered.
- [Switch](https://github.com/sandbox-quantum/switch) for agents that share
  a room and report there without being asked.
- [claude-threads](https://github.com/anneschuth/claude-threads) for working
  with agents in a chat thread and reading along while they write.
- [Matt Pocock's skills](https://github.com/mattpocock/skills) for the
  glossary format, short decision records and separate reviews of
  requirements and project rules.
- [Sandcastle](https://github.com/mattpocock/sandcastle) for running coding
  agents in a sandbox and sending failed tests back to the writer.

## License and credit

[Ronny Fauth](AUTHORS) created Gladsheim as part of Gyllir. The
[Mozilla Public License 2.0](LICENSE) permits personal and commercial use.
You can run and adapt Gladsheim internally without publishing changes.
When distributing binaries outside your organization, tell recipients
how to obtain the covered source, including changes to MPL-covered files.

We appreciate [visible credit](ATTRIBUTION.md) in products that include
Gladsheim. This is voluntary. See also [project names and logos](TRADEMARKS.md)
and the [security policy](SECURITY.md).
