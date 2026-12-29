# Changelog

## Unreleased

- Adopted work becomes one commit with your Git name and address and a message from the assignment. Change them with `--author` and `--message`, in the form under **8** or with `!glad work adopt | Message`. The preview shows that its content and parent match the reviewed work. Without a Git identity in the checkout nothing is created. Restart the engine after the update (protocol 26). Branches adopted earlier keep their commit. Adopt again under a new branch name to replace it.
- You can still accept finished work after confirming another point or recording the room decision.
- The suggested `adopt branch` command includes the assignment ticket.
- The suggested `source add` command keeps the free space requested with `--reserve-mib`.
- Numbered and consecutive `FINDING` lines each get a point.
- The tally recognizes `file.rs#L41` and `file.rs:41:5` as references to line 41.
- If a rollout fails or is interrupted before installation, it restarts the services that were running.
- Mattermost retries temporary errors when checking assignment approvals and reports failed checks in the thread.
- Mattermost retries temporary errors when checking source approvals and tells you when it cannot verify a check mark.
- Mattermost preserves mentions and image syntax in inline code and fenced code blocks.
- Deleting a room turns on SQLite's `secure_delete` setting.
- GitHub pull request snapshots say that they omit review comments.
- Secret checks catch tokens after escaped newlines and values in `accessToken`, `clientSecret`, `DB_PASS` and `_authToken`.
- Secret checks skip variable references such as `token = response2_token`.
- Forseti selects an option named Yes or Ja when you type its name, even if it recommends another option.
- Forseti leaves a fact open when you answer “don't know”, “keine Ahnung”, “weiss nicht” or “weiß nicht”.
- Pull request titles now hide local paths, IP addresses and room IDs just like the body.
- Pull request text also hides file URLs and paths under /srv, /opt, /mnt and /var.
- The terminal keeps decision entries and selects the field that needs correction.
- You can paste a single line into repository fields in the terminal.
- A negated request no longer proposes an assignment.
- Assignment profile selection accepts participant names with capital letters.
- Native turns accept tool output lines up to 16 MiB and report when client output is too large.
- Assignment diffs mark binary and non-UTF-8 files and preserve the original bytes in Git.
- Assignments allow trailing spaces, CRLF and heading underlines while still blocking unresolved conflicts.
- Checkouts accept unchanged files that Git would normalize and keep them out of assignment changes.
- `source add` and `source local` check the commit before registration and name files that differ after checkout.
- Mattermost retries replies when a connection fails before posting and still avoids duplicate posts.
- After 40 seconds, Mattermost reports a slow room start in the thread and follows up with the result.
- Mattermost accepts any capitalization of `!glad`, including `!Glad stop`.
- Mattermost tells you when a command expired before it could run.
- The bridge logs which service failed and why, then logs when it recovers.
- Preparing a checkout for a fresh voice or a recheck lets other rooms save answers while Git runs.
- The engine saves finished native answers before booking them, retries a busy database and recovers pending answers once on restart.
- Fresh Codex clients no longer list skills from `~/.agents/skills` in the prompt, even when resuming a room.
- Claude Code retries keep the turn running and show the attempt number when the provider is overloaded.
