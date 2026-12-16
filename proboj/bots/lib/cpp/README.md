# C++ bot library

`botlib.hpp` is header-only. Include it from a source file in `proboj/bots/`:

```cpp
#include "lib/cpp/botlib.hpp"

class Bot : public proboj::Bot {
protected:
    void decide() override {
        act(step_toward({200, 0}), false);
    }
};

int main() {
    Bot().run();
}
```

- `pos.hpp` — `Pos{x, y}` with `+`, `==`, `!=` and `<`.
- `protocol.hpp` — reads blocks and writes replies.
- `planner.hpp` — wraps the Rust planner C ABI in a `RoutePlanner` class.
- `botlib.hpp` — state, terrain, movement and the `Bot` base class.

`Bot` is ordered by job: lifecycle, strategy, output, state queries, terrain,
movement, planning, then turn internals. State fields live at the end of the
class.

`planner.hpp` loads `libtunneler_route_capi` at runtime. It checks the path in
`TUNNELER_ROUTE_LIB`, then `route/capi/`, `route/target/release/` and
`route/target/debug/` under the working directory. A bot started outside the
package needs the variable or a `route/` tree under its working directory.

`Route` carries whole turns and energy on the protocol's `0..1000` scale.

`run()` adds a `TIMING` line to every reply with the time spent on the turn and
in `decide()`; the debug overlay shows it. A bot does not need to do anything
for that.

You may modify any of them and include them with your submission.
