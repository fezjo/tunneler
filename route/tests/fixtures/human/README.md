# Human route maps

Thirteen `TUNMAP01` maps from recorded human games, one per game with at least
four named players and no bot seats. Each is the last keyframe of the game's
last round, so it contains the tunnels and damage from every earlier round. All
start at base 0 and end at base 1, snapped to the nearest fitting cell
reachable from base 0.

`manifest.tsv` lists game, round, human count, rounds in the game, map size,
keyframe tick, base endpoints and file name.

The source replays are not retained; treat these maps as fixed fixtures.
