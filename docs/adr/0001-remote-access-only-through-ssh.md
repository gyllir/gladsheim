# Remote access only through SSH

The engine listens on a local socket and opens no network port. Working from
another device means running the terminal or the command line on the engine's
host through SSH. A port of its own would need accounts, encryption and key
handling that SSH already has. The price is that a phone reaches a room only
through the Mattermost bridge.
