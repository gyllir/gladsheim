# Changelog

## Unreleased

- Adopted work becomes one commit with your Git name and address and a message from the assignment. Change them with `--author` and `--message`, in the form under **8** or with `!glad work adopt | Message`. The preview shows that its content and parent match the reviewed work. Without a Git identity in the checkout nothing is created. Restart the engine after the update (protocol 26). Branches adopted earlier keep their commit. Adopt again under a new branch name to replace it.
- You can still accept finished work after confirming another point or recording the room decision.
- Mattermost retries replies when a connection fails before posting and still avoids duplicate posts.
- After 40 seconds, Mattermost reports a slow room start in the thread and follows up with the result.
- Mattermost accepts any capitalization of `!glad`, including `!Glad stop`.
- Mattermost tells you when a command expired before it could run.
- The bridge logs which service failed and why, then logs when it recovers.
- Preparing a checkout for a fresh voice or a recheck lets other rooms save answers while Git runs.
- The engine saves finished native answers before booking them, retries a busy database and recovers pending answers once on restart.
- Fresh Codex clients no longer list skills from `~/.agents/skills` in the prompt, even when resuming a room.
- Claude Code retries keep the turn running and show the attempt number when the provider is overloaded.
