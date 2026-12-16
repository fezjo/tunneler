#pragma once

// Header-only Proboj bot library.
//
// Coordinates are base-relative pixels. Energy and shield are 0..1000. Every
// cooldown, burn and respawn timer is in turns. The route planner loads
// libtunneler_route_capi at runtime. Subclass Bot, override decide(), and call
// run().

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdlib>
#include <iostream>
#include <map>
#include <optional>
#include <sstream>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "planner.hpp"
#include "protocol.hpp"

using namespace std;

namespace proboj {

// Directions in clockwise order from north.
inline const vector<string> dirs = {
    "n", "ne", "e", "se", "s", "sw", "w", "nw"};

// One-pixel step for a direction; (0, 0) for an unknown direction.
inline Pos delta(const string& d) {
    if (d == "n") return {0, -1};
    if (d == "ne") return {1, -1};
    if (d == "e") return {1, 0};
    if (d == "se") return {1, 1};
    if (d == "s") return {0, 1};
    if (d == "sw") return {-1, 1};
    if (d == "w") return {-1, 0};
    if (d == "nw") return {-1, -1};
    return {0, 0};
}

// Index of a direction in dirs, or -1 when it is unknown.
inline int dir_index(const string& d) {
    for (int i = 0; i < static_cast<int>(dirs.size()); ++i) {
        if (dirs[i] == d) return i;
    }
    return -1;
}

// Chebyshev distance: king-move distance on the 8-way grid.
inline int cheb(Pos a, Pos b) {
    return max(abs(a.x - b.x), abs(a.y - b.y));
}

// One tank from the normalized server view.
struct Tank {
    // "team:number", or "self" for the viewer.
    string name;
    // Whether the tank is alive.
    bool alive = true;
    // Base-relative pixel x.
    int x = 0;
    // Base-relative pixel y.
    int y = 0;
    // Facing direction.
    string dir = "e";
    // Normalized energy, 0..1000.
    int energy = 0;
    // Normalized shield, 0..1000.
    int shield = 0;
    // Turns until the gun can fire.
    int cooldown = 0;
    // Bullets the tank may still fire.
    int bullets = 6;
    // Turns until respawn, or 0.
    int respawn = 0;
    // Turns until homebase damage starts.
    int burn_start = 0;
    // Turns outside until the camp meter clears.
    int burn_reset = 0;
    // Whether the tank carries a mine.
    bool mine = false;

    // Base-relative position.
    Pos pos() const { return {x, y}; }
};

// Base class for a bot. The server protocol, normalized state and terrain are
// owned here; decide() only chooses one action for the turn.
class Bot {
public:
    virtual ~Bot() = default;

    // Read the init block, then serve turns until stdin closes.
    void run() {
        Protocol protocol;
        auto init = protocol.read_init();
        if (!init) return;
        world_w_ = init->world_w;
        world_h_ = init->world_h;
        view_w_ = init->view_w;
        view_h_ = init->view_h;
        max_turns_ = init->max_turns;

        while (auto update = protocol.read_turn()) {
            auto start = chrono::steady_clock::now();
            begin_turn();
            apply_turn(*update);
            auto decide_start = chrono::steady_clock::now();
            decide();
            auto decide_end = chrono::steady_clock::now();
            auto micros = [](auto from, auto to) {
                return chrono::duration_cast<chrono::microseconds>(to - from).count();
            };
            dbg_.push_back("TIMING " + to_string(micros(start, decide_end)) + " " +
                           to_string(micros(decide_start, decide_end)));
            protocol.reply(move_, fire_, says_, dbg_);
        }
    }

protected:
    // Strategy -------------------------------------------------------------

    // Override this in a bot. The default stops and does not fire.
    virtual void decide() { act("none", false); }

    // Set this turn's movement direction and fire flag.
    void act(const string& move, bool fire = false) {
        move_ = move;
        fire_ = fire;
    }

    // Queue a message to every teammate.
    void say(const string& text) { says_.push_back(text); }

    // Write one line to stderr.
    void log(const string& text) { cerr << text << '\n'; }

    // Add one line to the debug overlay.
    void dbg_text(const string& text) {
        dbg_.push_back("DBG_TEXT " + text.substr(0, 120));
    }

    // State queries --------------------------------------------------------

    // Base-relative position of this tank.
    Pos pos() const { return me_.pos(); }

    // Whether this tank is inside the recharge radius.
    bool in_own_base() const { return cheb(pos(), {0, 0}) <= 14; }

    // Terrain --------------------------------------------------------------

    // Known terrain code at a point, or 255 when unknown.
    int terrain_at(int x, int y) const {
        auto it = terrain_.find({x, y});
        return it == terrain_.end() ? 255 : it->second;
    }

    // Whether a point is rock, water, border or base wall.
    bool is_solid(int x, int y) const {
        int code = terrain_at(x, y);
        if (code == 255) return false;
        return code == 3 || code == 4 || (code >= 6 && code <= 8) || code >= 12;
    }

    // Whether a point can be dug or is still unknown.
    bool is_dirt(int x, int y) const {
        int code = terrain_at(x, y);
        return code == 255 || code == 1 || code == 2;
    }

    // Terrain letter to planner code, or 255 for an unknown letter.
    static int terrain_code(char letter) {
        switch (letter) {
        case 'E': return 0;
        case 'D': return 1;
        case 'S': return 3;
        case 'W': return 6;
        case 'L': return 9;
        case 'H': return 12;
        default: return 255;
        }
    }

    // Movement -------------------------------------------------------------

    // Whether the tank footprint fits when entering direction d from at.
    bool can_step(Pos at, const string& d) const {
        int di = dir_index(d);
        if (di < 0) return false;
        Pos step = delta(d);
        int bx = at.x + step.x;
        int by = at.y + step.y;
        for (int y = -3; y <= 3; ++y) {
            unsigned bits = shapes_[di][y + 3];
            for (int x = -3; x <= 3; ++x) {
                if ((bits & (1u << (x + 3))) && is_solid(bx + x, by + y)) {
                    return false;
                }
            }
        }
        return true;
    }

    // Whether entering direction d from at digs dirt or unknown ground.
    bool is_digging(Pos at, const string& d) const {
        int di = dir_index(d);
        if (di < 0) return false;
        Pos step = delta(d);
        for (int y = -3; y <= 3; ++y) {
            unsigned bits = shapes_[di][y + 3];
            for (int x = -3; x <= 3; ++x) {
                if ((bits & (1u << (x + 3))) &&
                    is_dirt(at.x + step.x + x, at.y + step.y + y)) {
                    return true;
                }
            }
        }
        return false;
    }

    // Passable move closest to goal, preferring the current direction.
    string step_toward(Pos goal) const {
        string best = "none";
        pair<int, int> best_key{1 << 30, 1 << 30};
        for (const auto& d : dirs) {
            if (!can_step(pos(), d)) continue;
            Pos next = pos() + delta(d);
            pair<int, int> key{cheb(next, goal), d == me_.dir ? 0 : 1};
            if (best == "none" || key < best_key) {
                best = d;
                best_key = key;
            }
        }
        return best;
    }

    // Next move along a path, or "none". Off the path, resumes from the
    // nearest cell; a blocked next cell falls back to the best step to the goal.
    string step_along(const vector<Pos>& path) const {
        if (path.empty() || path.back() == pos()) return "none";
        auto at = find(path.begin(), path.end(), pos());
        if (at == path.end()) {
            at = min_element(path.begin(), path.end(), [&](Pos a, Pos b) {
                return cheb(a, pos()) < cheb(b, pos());
            });
        }
        if (next(at) == path.end()) return step_toward(path.back());
        for (const auto& d : dirs) {
            if (pos() + delta(d) == *next(at) && can_step(pos(), d)) return d;
        }
        return step_toward(path.back());
    }

    // Clamp a base-relative point to the planner bounds with a margin.
    Pos clamp_to_bounds(Pos at, int margin = 8) const {
        int x = max(-origin_x_ + margin, min(origin_x_ - margin, at.x));
        int y = max(-origin_y_ + margin, min(origin_y_ - margin, at.y));
        return {x, y};
    }

    // Planning -------------------------------------------------------------

    // Global route to goal in base-relative cells. The returned Route carries
    // whole turns and normalized (0..1000) energy.
    optional<Route> route(Pos goal, uint64_t price, uint64_t weight = 4) {
        if (!planner_.ok()) return nullopt;
        auto found = planner_.route(to_planner(pos()), to_planner(goal), price, weight);
        if (!found) return nullopt;
        for (auto& cell : found->path) cell = from_planner(cell);
        return found;
    }

    // Local window around a global route. Costs make danger cells expensive
    // without making them impassable. The returned Route carries whole turns
    // and normalized energy.
    optional<Route> window(const vector<Pos>& global, uint64_t price,
                           int radius = 96, uint64_t weight = 1,
                           const vector<CellCost>& costs = {}) {
        if (!planner_.ok() || global.empty()) return nullopt;
        vector<Pos> path;
        path.reserve(global.size());
        for (const auto& cell : global) path.push_back(to_planner(cell));
        vector<CellCost> mapped;
        mapped.reserve(costs.size());
        for (const auto& cost : costs) {
            mapped.push_back({to_planner(cost.pos), cost.extra});
        }
        auto found = planner_.window(to_planner(pos()), price, path, radius,
                                     weight, mapped);
        if (!found) return nullopt;
        for (auto& cell : found->path) cell = from_planner(cell);
        return found;
    }

    // Whether every step of a path is still passable.
    bool route_valid(const vector<Pos>& path) {
        if (path.empty()) return false;
        vector<Pos> mapped;
        mapped.reserve(path.size());
        for (const auto& cell : path) mapped.push_back(to_planner(cell));
        return planner_.valid(mapped);
    }

    // Convert a base-relative cell to planner grid coordinates.
    Pos to_planner(Pos cell) const {
        return {cell.x + origin_x_, cell.y + origin_y_};
    }

    // Convert a planner grid cell to base-relative coordinates.
    Pos from_planner(Pos cell) const {
        return {cell.x - origin_x_, cell.y - origin_y_};
    }

    // Send queued terrain changes to the planner, or build it on the first
    // turn.
    void sync_planner() {
        if (!planner_tried_) {
            planner_tried_ = true;
            if (!planner_.open(planner_map(), 3)) {
                log("route planner failed to load; routing is disabled");
            }
        } else if (planner_.ok()) {
            if (!planner_.update_dig(to_planner_cells(dig_cells_), true)) {
                log("route planner rejected a dig update");
            }
            if (!planner_.update_stone(to_planner_cells(stone_cells_))) {
                log("route planner rejected a stone update");
            }
        }
        dig_cells_.clear();
        stone_cells_.clear();
    }

    // Cells inside the planner grid, in planner coordinates.
    vector<Pos> to_planner_cells(const vector<Pos>& cells) const {
        vector<Pos> mapped;
        for (const auto& cell : cells) {
            Pos at = to_planner(cell);
            if (at.x >= 0 && at.y >= 0 && at.x < grid_w_ && at.y < grid_h_) {
                mapped.push_back(at);
            }
        }
        return mapped;
    }

    // Serialize the known terrain and tank footprints for the Rust planner.
    vector<uint8_t> planner_map() {
        int inset = min(160, max(0, min(world_w_, world_h_) / 2 - 1));
        origin_x_ = world_w_ - 1 - inset;
        origin_y_ = world_h_ - 1 - inset;
        grid_w_ = 2 * origin_x_ + 1;
        grid_h_ = 2 * origin_y_ + 1;
        vector<uint8_t> tiles(grid_w_ * grid_h_, 1);
        for (int y = 0; y < 3; ++y) {
            fill(tiles.begin() + y * grid_w_, tiles.begin() + (y + 1) * grid_w_, 4);
            fill(tiles.begin() + (grid_h_ - 1 - y) * grid_w_,
                 tiles.begin() + (grid_h_ - y) * grid_w_, 4);
        }
        for (int y = 3; y < grid_h_ - 3; ++y) {
            fill(tiles.begin() + y * grid_w_, tiles.begin() + y * grid_w_ + 3, 4);
            fill(tiles.begin() + y * grid_w_ + grid_w_ - 3,
                 tiles.begin() + y * grid_w_ + grid_w_, 4);
        }
        for (const auto& [cell, code] : terrain_) {
            Pos at = to_planner(cell);
            if (at.x >= 0 && at.y >= 0 && at.x < grid_w_ && at.y < grid_h_) {
                tiles[at.y * grid_w_ + at.x] = static_cast<uint8_t>(code);
            }
        }

        vector<uint8_t> data;
        auto u32 = [&](uint32_t value) {
            for (int i = 0; i < 4; ++i) data.push_back((value >> (8 * i)) & 0xff);
        };
        auto i32 = [&](int32_t value) { u32(static_cast<uint32_t>(value)); };
        auto i8 = [&](int8_t value) {
            data.push_back(static_cast<uint8_t>(value));
        };

        for (char c : string("TUNMAP01")) data.push_back(static_cast<uint8_t>(c));
        u32(grid_w_);
        u32(grid_h_);
        i32(0);
        i32(0);
        i32(1);
        i32(1);
        data.insert(data.end(), tiles.begin(), tiles.end());
        for (const auto& shape : shapes_) {
            vector<Pos> pixels;
            for (int y = -3; y <= 3; ++y) {
                unsigned bits = shape[y + 3];
                for (int x = -3; x <= 3; ++x) {
                    if (bits & (1u << (x + 3))) pixels.push_back({x, y});
                }
            }
            u32(static_cast<uint32_t>(pixels.size()));
            for (const auto& pixel : pixels) {
                i8(static_cast<int8_t>(pixel.x));
                i8(static_cast<int8_t>(pixel.y));
                data.push_back(0);
            }
        }
        return data;
    }

    // Turn internals -------------------------------------------------------

    // Reset per-turn state before applying a server update.
    void begin_turn() {
        living_enemies_.clear();
        bullets_.clear();
        messages_.clear();
        says_.clear();
        dbg_.clear();
        move_ = "none";
        fire_ = false;
    }

    // Apply one parsed turn and forward terrain changes to the planner.
    void apply_turn(const TurnUpdate& update) {
        turn_ = update.turn;
        if (update.round) round_ = *update.round;
        if (update.wins) wins_ = *update.wins;
        if (!update.respawns.empty()) respawns_ = update.respawns[0];
        messages_ = update.messages;
        for (const auto& warning : update.warnings) log(warning);

        for (const auto& [team, base] : update.bases) {
            if (team != 0) enemy_bases_[team] = base;
        }

        for (const auto& player : update.players) {
            Tank tank;
            tank.name = to_string(player.team) + ":" + to_string(player.number);
            tank.alive = player.alive();
            tank.x = player.x;
            tank.y = player.y;
            tank.dir = player.dir;
            tank.energy = player.energy;
            tank.shield = player.shield;
            tank.bullets = player.bullets;
            tank.cooldown = player.cooldown;
            tank.mine = player.mine;
            tank.burn_start = player.burn_start;
            tank.burn_reset = player.burn_reset;
            tank.respawn = player.respawn;
            if (player.team == 0) {
                if (player.number == 0) {
                    me_ = tank;
                    me_.name = "self";
                } else {
                    allies_[player.number] = tank;
                }
            } else {
                known_enemies_[tank.name] = tank;
                if (tank.alive) living_enemies_[tank.name] = tank;
            }
        }

        for (const auto& bullet : update.bullets) {
            bullets_.push_back({bullet.x, bullet.y, bullet.dir, bullet.team});
        }

        for (const auto& terrain : update.terrain) {
            int code = terrain_code(terrain.kind);
            if (code == 255) continue;
            for (const auto& cell : terrain.cells) {
                int old = terrain_at(cell.x, cell.y);
                if (old == code) continue;
                terrain_[cell] = code;
                if (code == 0 && (old == 255 || old == 1 || old == 2)) {
                    dig_cells_.push_back(cell);
                } else if ((code == 3 || code == 4 ||
                            (code >= 6 && code <= 8) || code >= 12) &&
                           (old == 255 || old == 0 || old == 1 || old == 2)) {
                    stone_cells_.push_back(cell);
                }
            }
        }
        sync_planner();
    }

    // State ----------------------------------------------------------------
    //
    // Class-owned state uses a trailing underscore, following Google's C++
    // style: it marks base-class state and separates it from locals and
    // parameters.

    // World width from the init block.
    int world_w_ = 768;
    // World height from the init block.
    int world_h_ = 384;
    // Pane width from the init block.
    int view_w_ = 76;
    // Pane height from the init block.
    int view_h_ = 71;
    // Turn cap from the init block.
    int max_turns_ = 5000;
    // Current turn, starting at 1.
    int turn_ = 0;
    // Current round, starting at 0.
    int round_ = 0;
    // Planner grid x origin.
    int origin_x_ = 0;
    // Planner grid y origin.
    int origin_y_ = 0;
    // Planner grid width.
    int grid_w_ = 0;
    // Planner grid height.
    int grid_h_ = 0;
    // Wins per team, own team first.
    vector<int> wins_;
    // Remaining respawns for this bot's team.
    int respawns_ = 0;
    // This bot's tank.
    Tank me_;
    // Teammate number to tank.
    map<int, Tank> allies_;
    // Living discovered enemies, name to tank.
    map<string, Tank> living_enemies_;
    // Every discovered enemy, including dead and respawning ones.
    map<string, Tank> known_enemies_;
    // Known cell to terrain code.
    map<Pos, int> terrain_;
    // Enemy team number to base centre.
    map<int, Pos> enemy_bases_;
    // Bullets in shared panes as (x, y, direction, team).
    vector<tuple<int, int, string, int>> bullets_;
    // Previous turn's messages as (sender number, text).
    vector<pair<int, string>> messages_;
    // Outgoing SAY lines.
    vector<string> says_;
    // Outgoing debug lines.
    vector<string> dbg_;
    // Queued dirt -> empty cells for the planner.
    vector<Pos> dig_cells_;
    // Queued stone cells for the planner.
    vector<Pos> stone_cells_;
    // Outgoing movement direction.
    string move_ = "none";
    // Outgoing fire flag.
    bool fire_ = false;
    // Route planner, loaded on the first turn.
    RoutePlanner planner_;
    // Whether loading the planner has been attempted.
    bool planner_tried_ = false;

private:
    // Seven rows of the tank footprint, one bit per x offset from -3..3.
    static constexpr unsigned char shapes_[8][7] = {
        {0x08, 0x2a, 0x3e, 0x3e, 0x3e, 0x3e, 0x22},
        {0x08, 0x2c, 0x1e, 0x7f, 0x3c, 0x18, 0x08},
        {0x00, 0x3f, 0x1e, 0x7e, 0x1e, 0x3f, 0x00},
        {0x08, 0x18, 0x3c, 0x7f, 0x1e, 0x2c, 0x08},
        {0x22, 0x3e, 0x3e, 0x3e, 0x3e, 0x2a, 0x08},
        {0x08, 0x0c, 0x1e, 0x7f, 0x3c, 0x1a, 0x08},
        {0x00, 0x7e, 0x3c, 0x3f, 0x3c, 0x7e, 0x00},
        {0x08, 0x1a, 0x3c, 0x7f, 0x1e, 0x0c, 0x08},
    };
};

} // namespace proboj
