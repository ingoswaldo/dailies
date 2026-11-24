# One host process runs the core

The Rust core runs inside exactly one **host** process at a time: `dailies serve` in M0, the macOS app from M1 on. A lock file enforces this. Every other `dailies` command, and any agent hook calling back into Dailies, is a client of that host over the loopback control endpoint. Quitting the host stops all agents and environments after a confirmation; restarting restores sessions from the store (environments come back up, agents resume where their CLI supports it). The app stays alive in the menu bar when its window closes.

## Considered Options

- **Background daemon (LaunchAgent) with the app and CLI as clients.** Agents would survive app restarts and reattach would be trivial. Rejected for now: UniFFI would become an RPC client, terminal bytes would cross IPC, and there would be one more process to install and update. Because every non-host caller already goes through the control endpoint, moving the host into a daemon later changes no client.
- **Every process embeds its own core.** Rejected: the CLI and the app would fight over the proxy port, port allocations and the store.

## Later changes

- [ADR-0016](0016-on-linux-the-gtk-app-is-the-host.md) makes the Linux app the host on Linux. It has no menu bar to stay alive in, so closing its window quits the host, after the same confirmation.
