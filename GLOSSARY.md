# Gladsheim

One person and their coding agents discuss a question in one place, keep the
disagreement visible and record what was decided. One word per thing: use the
bold word in code, interface and documentation when you touch them.

## Rooms

**Room**:
One question with its participants, their turns and the outcome.
_Avoid_: thread, topic, review (for a room of any kind)

**Conversation**:
A room in which everyone reads everything from the start.
_Avoid_: chat, discussion, brainstorm (a conversation with a different standing instruction)

**Review**:
A room whose first opinions stay hidden from each other until the reveal.
_Avoid_: check, audit

**Reveal**:
Showing all first opinions of a review at the same time.
_Avoid_: release, publish

**Thread**:
The Mattermost thread a room is linked to.
_Avoid_: using it for the room itself

**Share**:
Linking a local room to a thread after reading what will be posted.
_Avoid_: bind, publish, export

## Who takes part

**Owner**:
The one person who owns the home, starts turns and decides.
_Avoid_: user, admin

**Seat**:
One of up to eight places in a room, A to H. It keeps its history when the one answering changes.
_Avoid_: slot, reviewer

**Participant**:
Whoever answers from a seat, under the name shown in the room.
_Avoid_: member, speaker

**Fresh client**:
A model client Gladsheim starts for one turn. It knows only what the room hands over.
_Avoid_: native run, worker

**Running session**:
An agent the owner already works with that holds a seat and brings its own memory.
_Avoid_: attached client, watcher

**Profile**:
Provider, model and effort of a fresh client.
_Avoid_: pair, provider (for the whole triple)

**Group**:
A saved set of profiles and roles for reuse.
_Avoid_: lineup

## Speaking

**Turn**:
One answer asked of one seat.
_Avoid_: job (the identifier of a turn), run, reply

**Round**:
The turns one message from the owner opens.
_Avoid_: discussion

**Turns left**:
How many more turns the room may start.
_Avoid_: budget, remaining

**Note to a participant**:
A paragraph starting with `@Name`. It asks for no answer.
_Avoid_: mention

**Report**:
What a running session tells the room without having been asked.
_Avoid_: status update, notification

**Step**:
What a fresh client is doing right now, as a sign of life. It proves nothing.
_Avoid_: progress, activity

**Second opinion**:
A conversation a running session opens to ask one other agent while it keeps working.
_Avoid_: consultation, council

## Moderation

**Forseti**:
A model asked to plan, summarize or put the next question. It recommends and never decides.
_Avoid_: moderator, advisor

**Guide**:
A prepared sequence of questions. No model is involved.
_Avoid_: moderator, template

## Outcome

**Finding**:
One defect a reviewer reports in an independent review. Revealing the review makes it a **Point**.
_Avoid_: issue, problem

**Point**:
One claim that can be confirmed, rejected, deferred or marked as fixed on its own.
_Avoid_: flag, issue

**Tally**:
Counts of answers, findings, assignment steps and reported usage for each profile.

**Base**:
The commit a change under review starts from.
_Avoid_: parent, target

**Decision**:
What the owner settled in a room, with its evidence and the objections left open.
_Avoid_: result, conclusion

**Assignment**:
A bounded implementation the owner approved, followed by an independent review.
_Avoid_: work, task, job

## Running it

**Home**:
The private directory with the database and settings of one owner.
_Avoid_: profile, workspace

**Engine**:
The one process that writes to a home. Terminal, command line and bridge ask it.
_Avoid_: core, server, daemon

**Bridge**:
The process that connects one private Mattermost channel to the engine.
_Avoid_: bot, adapter

**Working copy**:
The separate checkout a participant reads or changes.
_Avoid_: workspace, snapshot

**VM**:
The disposable virtual machine in which a fresh client may run commands for one turn.
_Avoid_: sandbox (for the VM), container
