# Changelog

## Unreleased

- You can still accept finished work after confirming another point or recording the room decision.
- Preparing a checkout for a fresh voice or a recheck lets other rooms save answers while Git runs.
- The engine saves finished native answers before booking them, retries a busy database and recovers pending answers once on restart.
- Fresh Codex clients no longer list skills from `~/.agents/skills` in the prompt, even when resuming a room.
- Claude Code retries keep the turn running and show the attempt number when the provider is overloaded.
