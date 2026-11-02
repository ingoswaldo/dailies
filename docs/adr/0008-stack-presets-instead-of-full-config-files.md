# Stack presets instead of full config files

Dailies ships built-in **stack presets** (Laravel first; Rails, Node and Django later) that supply a project's defaults: which env keys to rewrite, how to read the database connection, the dependency pairs (lockfile → directory → install command), the process source, and which process receives the session URL. A project's `.dailies.toml` names its preset (`stack = "laravel"`) and holds only what differs; `.dailies.local.toml` holds personal overrides. The effective config is always visible through `dailies config show` and the Add-project screen. Mistakes in a preset (such as running `key:generate` after cloning a database) are then fixed once in Dailies instead of in every repository.

## Considered Options

- **Generate a complete, explicit `.dailies.toml` per project** (what the first prototype showed). More transparent and independent of the Dailies version, but every repository would carry a large copy of the defaults, and fixes to them would never reach existing projects.

## Consequences

- A preset change can alter the behavior of existing projects, so preset changes are listed in release notes, and `dailies config show` marks where each value came from (preset, `.dailies.toml`, or `.dailies.local.toml`).
