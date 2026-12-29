# Security policy

## Report a vulnerability

[Send a private vulnerability report through GitHub](https://github.com/gyllir/gladsheim/security/advisories/new).
You can also open the repository's **Security** tab and choose
**Report a vulnerability**. Please keep sensitive details out of public
issues, pull requests and discussions.

Include the following information where available.

- The affected commit or package, the operating system and the output of
  `gladsheim --version` and `gladsheim doctor`
- Whether the Mattermost bridge was involved, and which native clients
- The expected behavior, observed behavior and potential impact
- A minimal example using synthetic data from an environment you control

Remove credentials, tokens and private conversation content. Keep real
room histories, decisions and notes out of attachments.

## What Gladsheim protects, and what it does not

Gladsheim is a single-user tool. It runs as your local user and is no
security boundary against that user or against other software running
under the same account.

- **Engine.** One process holds the SQLite database in the Gladsheim home
  and listens on a local socket or named pipe for the same user. It opens
  no network port. Remote use goes through your own SSH access.
- **Native clients.** With native start enabled, the engine starts the
  installed Claude and Codex command-line clients with your sign-ins. They
  act with your rights. Gladsheim bounds how many turns a room may take.
  It does not confine what a client does on the machine.
- **Virtual machines.** In a room with `gladsheim vm ROOM on` each answer
  runs in its own Docker Sandboxes VM with a clone of the reviewed commit
  and a placeholder instead of your login. The boundary is the VM and your
  `sbx` network policy, both provided by Docker. With the `balanced` policy
  a client can still send project content to allowed sites. Assignments
  run outside the VM.
- **Running sessions.** A session that takes a seat with `gladsheim turn`
  brings its own context and tools. Gladsheim records its answers and has
  no control over the session itself.
- **Mattermost bridge.** The optional bridge uses a bot token for one
  private channel and accepts commands from the one configured owner.
  Whoever can post as that owner, or read the bot token, can steer rooms.
  Everything shared to the channel is stored by your Mattermost server.
- **Room content.** Questions, answers, decisions and notes are stored
  unencrypted in the Gladsheim home. Text from participants and imported
  sources is data. Treat it as untrusted when it asks for actions.
- **Project tests.** Implementation orders run a project test and its
  optional setup command in a bubblewrap sandbox on Linux. Other systems
  refuse both unless the owner allows an unsandboxed test.

## Versions and disclosure

Gladsheim is a pilot. Development targets the current main branch.
There are no maintained release branches or guaranteed backports.
Reports about older builds are welcome. Include the commit identifier
even if you cannot reproduce the behavior on the current branch.

Use the private report to coordinate verification, remediation and
disclosure. Please agree on publication timing with the maintainers
before sharing technical details publicly.
