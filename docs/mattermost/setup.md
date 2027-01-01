# Configure on a Linux host with user systemd

These steps cover a **new** installation. For an existing service see
[rollout](#roll-out-a-new-build-on-the-host). Use a normal account with
user systemd, LoadCredential support, Git, Python 3.11+ and your chosen
native clients on the service PATH. Sign in as the engine owner.

The services stop when you log out. To keep them running and to start them at boot, allow it
once with `loginctl enable-linger`. They also have a shorter PATH than your shell.
`systemctl --user show-environment` shows it. If a client is missing there, add its directory with
`systemctl --user edit gladsheim-engine.service`:

```ini
[Service]
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
```

For Codex, run `gladsheim doctor` with the service environment. The engine
needs a ChatGPT file login and a working permission profile. Each seat in
each room and each assignment step has a private Codex home. The bridge
receives no login copy. See [Codex file access](../reviews.md#codex-file-access).

For `!glad vm on` the engine host also needs `sbx` on the service PATH and a
sign-in there. See [virtual machines](../reviews.md#run-commands-in-a-virtual-machine).

**Contents**

- [Install the host files](#install-the-host-files)
- [Connect one private channel](#connect-one-private-channel)
- [Start and check the services](#start-and-check-the-services)
- [Roll out a new build on the host](#roll-out-a-new-build-on-the-host)
- [One settings file for the terminal and chat](#one-settings-file-for-the-terminal-and-chat)
- [Let others read along](#let-others-read-along)
- [Recovery and limits](#recovery-and-limits)
- [Rehearse](#rehearse)

## Install the host files

Run these commands in one shell from the root of an extracted Linux
pilot ZIP. For a source build, set `binary=./target/debug/gladsheim`
instead after [building](../install.md#try-it-offline). With Nix, run them
from a checkout and replace the `binary` line with these two. The link
protects the installed program from garbage collection.

```sh
nix build --out-link "$HOME/.local/state/gladsheim-program"
binary="$HOME/.local/state/gladsheim-program/bin/gladsheim"
```

```sh
umask 077
binary=./gladsheim
lib="$HOME/.local/lib/gladsheim-mattermost"
cfg="$HOME/.config/gladsheim-mattermost"
state="$HOME/.local/share/gladsheim-mattermost"
units="$HOME/.config/systemd/user"
export GLADSHEIM_HOME="$state/home" GLADSHEIM_WORK="$state/work"
mkdir -p "$lib" "$cfg" "$GLADSHEIM_HOME" "$GLADSHEIM_WORK" "$units"
"$binary" compatibility
install -m 700 "$binary" "$lib/gladsheim"
cd integrations/mattermost
install -m 600 bridge.py addressing.py assignment.py projects.py sources.py fresh.py steps.py successor.py transport.py texts.py de.json "$lib/"
install -m 600 gladsheim-engine.service gladsheim-mattermost.service "$units/"
python3 "$lib/bridge.py" --help
"$lib/gladsheim" setup
"$lib/gladsheim" defaults --global
```

Choose two profiles in `setup`. You can repeat a number to use the same
model twice. Check that the output of `defaults` names both seats.
If setup finds no usable profiles, check sign-in on this host and repeat
setup. For an existing config use `configure`. The prompt to open
`room` after setup is optional. The units start the native engine for you.

The units use their own home, so a plain `gladsheim` in your shell sees
other rooms. This starter opens the rooms of the services. `~/.local/bin`
must be on your PATH, also for commands over SSH.

```sh
mkdir -p "$HOME/.local/bin"
cat > "$HOME/.local/bin/gladsheim-room" <<'SH'
#!/bin/sh
umask 077
export GLADSHEIM_HOME="$HOME/.local/share/gladsheim-mattermost/home"
export GLADSHEIM_WORK="$HOME/.local/share/gladsheim-mattermost/work"
[ $# -gt 0 ] || set -- room --enable-native
exec "$HOME/.local/lib/gladsheim-mattermost/gladsheim" "$@"
SH
chmod 700 "$HOME/.local/bin/gladsheim-room"
```

`gladsheim-room` alone opens the terminal room. With arguments it is the
same as `gladsheim`, for example `ssh HOST gladsheim-room list`.

## Connect one private channel

The bridge needs a Mattermost server with HTTPS and a bot account of its own.

1. Let an administrator create a [bot account](https://developers.mattermost.com/integrate/reference/bot-accounts/)
   and give you its access token. The token does not expire by itself. Revoke it when you no
   longer need it.
2. Add the bot to your team. Create a **private** channel and add the bot there too. Nobody
   else should be in the channel.
3. Store only the token in `$cfg/access` with mode 0600. Keep it out of Git, logs and command
   arguments.
4. Create the settings. Use the channel name from the address in the browser and your own
   user name.

   ```sh
   python3 "$lib/transport.py" --settings https://mattermost.example.org "$cfg/access" \
     CHANNEL YOUR_NAME > "$cfg/room.json"
   ```

The address has no path. The file contains the immutable IDs, so later renames do no harm:

```json
{
  "url": "https://mattermost.example.org",
  "team": "TEAM_ID",
  "channel": "PRIVATE_CHANNEL_ID",
  "owner": "USER_ID",
  "language": "en",
  "conversation": false,
  "bot": "SERVICE_ACCOUNT_ID",
  "shared_defaults": true
}
```

The optional `language` setting controls channel messages. Omit it or use
`"en"` for English. Set it to `"de"` for German and restart the bridge.
Existing rooms stay linked. The terminal and command line stay English.
The bridge leaves questions, answers and code as written.

Both languages accept the German aliases. For example, `mehr`, `neu`,
`wechsel`, `punkte`, `vergleich` and `weiter` correspond to `extend`, `catch-up`,
`change-group`, `points`, `compare` and `continue`. You can still use
`teil`, `jetzt`, `lesbar`, `bis`, `ohne`, `ja`, `nein`, `frisch`, `frage`,
`kriterium`, `rot-grün`, `reihum`, `gleichzeitig` and `w20`.

To add a language, put a UTF-8 file named `xx.json` next to `bridge.py`.
Use two lower-case letters for `xx` and set `language` to that code.
Copy the English keys from `de.json` and translate the values. Keep all
placeholders such as `{name}` and use working commands. Missing entries
use English. The bridge refuses an invalid code or a missing catalog.
The engine supplies English handover text for languages other than German.

Run the read check first. It verifies the channel and service identity
and reports additional readers. Resolve any unexpected audience before
enabling the bridge.

```sh
python3 "$lib/transport.py" "$cfg/room.json" "$cfg/access"
```

If the server uses a CA of your own, set `SSL_CERT_FILE` to a file with this CA **and** the
CAs of your system, otherwise the bridge can no longer reach GitHub. Set the same variable for
the service with `systemctl --user edit gladsheim-mattermost.service`.

A question can have up to 8192 bytes. Mattermost itself accepts longer messages.

## Start and check the services

Enabling the bridge allows the owner to spend turns on these accounts.
The first poll starts at setup time. Leave `conversation` off to require
explicit commands.

```sh
systemctl --user daemon-reload
systemctl --user enable --now gladsheim-mattermost.service
systemctl --user is-active gladsheim-engine.service gladsheim-mattermost.service
```

Look for two `active` lines. In the channel, send `!glad help` and
`!glad defaults`. Check the replies and profiles before spending turns.
Then try a text-only review entirely in Mattermost.

1. Post `!glad review Does remaining >= 0 reject zero?` in the channel.
2. In its thread, wait for both replies to be ready and send `!glad reveal`.
3. Send `!glad b Evaluate the expression at zero.` in that thread.
4. After the answer, send `!glad decide Require a positive balance | 0 >= 0 is true`.
   Inspect the result with `!glad why`.

The review uses two model turns and the follow-up uses one. The decision
records your conclusion. For missing replies, inspect
[status and delivery](#recovery-and-limits) before retrying.

## Roll out a new build on the host

Download and [check](../install.md#start-from-a-pilot-zip) the new ZIP on the host that runs both
units. Extract it into a new, empty directory and run the rollout script from there.
From a source checkout the same command builds the program first.

    bash scripts/rollout.sh

It takes the program from the ZIP. In a checkout it builds with Nix if the host has it,
otherwise with Cargo. With Cargo it uses `CARGO_TARGET_DIR` if set. It checks a private copy
of the engine and uses that same copy for the trial and installation.
It stops the bridge and waits up to 15 minutes for the engine to become idle.
Set `GLADSHEIM_ROLLOUT_WAIT` to change this limit in seconds.
With both units stopped, it saves the programs
and checks SQLite backups of both databases under
`~/.local/state/gladsheim-rollouts/`. The new engine opens each room on a
copy of the backup with native work disabled. If this fails, the previous
services restart. Otherwise the script installs the new engine and the
bridge files from the commit. It keeps local `xx.json` language files
unless the commit supplies a file with the same name. The script allows
a minute for the engine to recover before checking the bridge.
After a successful rollout it keeps the newest five completed backups.
It removes incomplete backups outside the five most recent runs.
A new backup counts only after both databases pass their checks and
the `pending` directory becomes `before`. For a Nix build, `program`
beside each backup protects that build from garbage collection.

The engine service can start approved turns immediately. If either service
fails its checks, keep the new programs and both databases. The bridge
stays stopped. Check the [rollout
recovery steps](../update.md#recover-from-a-failed-rollout).

With `--detach` the script runs as its own user
unit, so a turn inside the engine can ask for the rollout and end before
the engine restarts. The unit inherits `CARGO_TARGET_DIR` and
`GLADSHEIM_ROLLOUT_WAIT` if set. Clients that wait with `turn --follow` keep waiting.

## One settings file for the terminal and chat

With the service home selected, use `gladsheim configure` to change
`[profiles]` and `[limits]`. In a checkout, `gladsheim configure --project`
edits the full project override. Compare `gladsheim defaults` with
`!glad defaults sample` in chat. For text-only questions the bridge uses
home settings. `!glad defaults` previews those settings without starting a
turn. An invalid pair blocks new sends. Use `!glad status` in an existing
thread to see its pinned profiles and remaining turns.

For a legacy room.json containing profiles, keep the same binary directory,
service home and bridge database. Stop the bridge and run

```sh
export GLADSHEIM_HOME="$HOME/.local/share/gladsheim-mattermost/home"
gladsheim configure --import-room "$HOME/.config/gladsheim-mattermost/room.json"
gladsheim defaults --global
```

Restart the bridge. The import keeps the previous pair and limits
(12 turns, 24 hours) and enables shared settings. If home settings already
differ, the command refuses to overwrite either file. Compare the values
and explicitly opt into the desired defaults by setting `shared_defaults`
to `true` in room.json. Keep the legacy profiles there unchanged. They
keep existing threads assigned to this channel. The bridge no longer starts
without `shared_defaults`. Verify project overrides
before creating project reviews. The engine stores the recipients, limits and
project of every conversation when it opens, so existing conversations keep
their choices across restarts.

## Let others read along

Gladsheim works for one person. To let colleagues follow, invite them to
the channel in Mattermost and send `!glad readers`. The reply names the
readers the service now accepts.

- Readers see **everything in the channel, including its earlier history**:
  questions, answers, previews, project names and paths.
- Only the owner's posts and reactions count. A reader's `!glad` command, ✅
  or plain message starts and approves nothing.
- Any change of members holds the service ("Channel or audience changed")
  until the owner sends `!glad readers` again. This includes changes made
  by an administrator or while the bridge was offline. The bridge checks
  the owner's post and thread before accepting the new readers.
  If that check fails, send `!glad readers` again. The bridge never retries
  this command on its own.
- Platform administrators remain trusted, and a reader can copy a post.

Letting other people ask or steer an agent is outside Gladsheim; see
[One person, their agents](../scope.md#one-person-their-agents).

## Recovery and limits

- Verify the channel membership before use. The bridge checks exact IDs,
  a private channel and the current source before starting and publishing.
  Membership checks and remote posting are separate network requests.
  Previously posted messages remain on the server. Adding another member
  can expose history. Local processes under the same OS identity remain trusted.
- Keep one bridge per channel and one state directory per configuration.
  Changes to legacy profile IDs, origin, team, channel, owner or service account
  require a fresh bridge database and new threads. For changes to readers,
  [confirm the readers](#let-others-read-along) instead. Preserve the previous state. For a token rotation replace only
  the protected access file, then restart the bridge and verify access.
- Check `journalctl --user -u gladsheim-mattermost` and the engine view after
  interruptions. When polling fails, the bridge logs which service failed
  (Mattermost or the engine) and why. It logs recovery once polling succeeds.
  The local bridge.db records incoming IDs and outbound intents. If the
  connection fails while checking the audience or thread, the bridge can
  retry the reply. When a post loses its receipt, the bridge looks for an exact
  match. It never posts a second copy. If the search finds no answer or test
  result, a notice says so and the round goes on. A missing notice does not
  block reveal. A repository result is kept until it is posted or the search
  finds nothing. Check the thread and engine before retrying.
  An interrupted or blocked command may require a new message.
  Avoid replaying an old database. There is no guaranteed delivery.
- The bridge reads the backlog in pages, oldest first. It saves its place
  and skips handled posts. If a channel or post check fails before the
  command takes effect, the bridge can retry within two minutes of the post.
  It checks the original message and room again. If the command expires
  while waiting, the bridge replies in the thread that it did not run.
  For controls such as
  `!glad stop` and `!glad pause`, it records the engine's last turn when
  it first sees the command. If the turn is unknown or has changed, send
  the command again. This includes rounds started in the terminal.
  The bridge never repeats a start after an uncertain reply.
  It refuses model commands older than two minutes when it first reads them.
  A question accepted in time can wait longer than two minutes. The bridge
  checks the post again and sends it when the running round finishes.
  Keep both host clocks synchronized.
  Stop intake with `systemctl --user disable --now gladsheim-mattermost`.
  Inspect active jobs before stopping the separate engine.
- Working files, command arguments, provider histories and chat data can
  contain sensitive text. Gladsheim is single-user: it does not implement
  delegation to other people or independent approvals.

## Rehearse

On Linux with a debug build from the repository root, run
`PATH="$PWD/target/debug:$PATH" python3 integrations/mattermost/check.py`.
This drives the actual engine with local fixtures and a simulated channel.
For a live rehearsal use a separate two-account private test channel.
Open two unrelated topics with distinct markers, restart the bridge, check
that an unrelated reveal leaves the first review hidden, pause in the TUI,
inspect status from chat, resume, reveal and compare the answers in attach.
Run one D20 follow-up. Count provider turns and unresolved receipts.

See [channel commands](use.md#use-it) and [repository setup](projects.md#manage-repositories-from-the-channel).
