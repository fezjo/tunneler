See the package top-level `README.md` for setup, running matches and submission.

# Proboj starter bots

`tunneler-scrim` and the online lobby scan this directory for `.py` and `.cpp`
files in path order. There is no roster.

- `pynimal.py` — Python starter using `lib/py/botlib.py`.
- `cinimal.cpp` — C++ starter using `lib/cpp/botlib.hpp` and `route/capi/`.
- `lib/py/` — shared Python helpers. `lib/` is not scanned as an entrant.
- `lib/cpp/` — shared C++ headers. `pos.hpp` defines `Pos`.

C++ entrants are compiled with `g++ -std=c++17 -O2` when a match starts.

The Python starter finds the bundled route extension in `route/python/`.
The route planner is provided by the judge after submission: do not put
`route/` in a bot archive. You may modify `lib/` and include it.
