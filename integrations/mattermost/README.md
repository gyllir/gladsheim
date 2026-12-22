# One private Mattermost room on a local engine

This opt-in pilot takes text questions from one private channel. Its owner
and a dedicated service account work there; anyone else the owner invites
[reads along](../../docs/mattermost/setup.md#let-others-read-along). It uses HTTPS polling
and a local engine on the bridge host. The selected profiles run under the engine
owner's account. Use only a trusted personal test channel. A Mattermost
account with access to the owner's session can spend the owner's model turns.

**Mattermost can be your only front end.** [Set up the Linux host once](../../docs/mattermost/setup.md#configure-on-a-linux-host-with-user-systemd)
from a shell. The engine and bridge run as user services. No terminal UI
needs to be running. The host still needs working client logins and access
to the repositories you choose. To also use the terminal, connect it to
[that same home](../../docs/mattermost/use.md#continue-on-the-desktop). See [what leaves the host](../../docs/data.md#what-leaves-the-machine).

Start with `!glad help` in the channel. This lists the profiles without
launching a model.

- [Set up the bridge](../../docs/mattermost/setup.md#configure-on-a-linux-host-with-user-systemd) and check the services, settings and channel access.
- [Use the private channel](../../docs/mattermost/use.md#use-it) to ask a question, follow a round and record the outcome.
- [Work with projects](../../docs/mattermost/projects.md#find-a-repository-and-ask-both-reviewers) to review a commit or approve an assignment.
- [Return to the Gladsheim guide](../../README.md#guide) for local rooms and running sessions.
