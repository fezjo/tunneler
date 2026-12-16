# Proboj bots

The Python and C++ starters and the shared `lib/`. `roster.json` lists each bot
as `{id, name, file}` in entrant order.

- `id` — 6 lowercase letters, assigned once and never changed. The arena state
  is keyed by it.
- `name` — what the arena, the CLI and the web show.
- `file` — the source, relative to this directory.

To rename a bot, change `file` and/or `name`; leave `id` alone. To add a bot,
append an entry. Ids and names must be unique.

The Python bots need no build step. The protocol is in `docs/PROBOJ.md`; the
shared helper API is in `lib/py/README.md` for Python and `lib/cpp/README.md`
for C++.
