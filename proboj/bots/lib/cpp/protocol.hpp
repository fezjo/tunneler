#pragma once

// Proboj wire protocol: read the init and turn blocks, write one reply per turn.

#include <iostream>
#include <optional>
#include <sstream>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "pos.hpp"

using namespace std;

namespace proboj {

// Match settings from the initial block.
struct Init {
    // World width in pixels.
    int world_w = 768;
    // World height in pixels.
    int world_h = 384;
    // Pane width in pixels.
    int view_w = 76;
    // Pane height in pixels.
    int view_h = 71;
    // Turn cap.
    int max_turns = 5000;
    // Own base centre, always (0, 0) in the bot's view.
    Pos base{0, 0};
};

// One player line from a turn block.
struct PlayerUpdate {
    // Normalized team number; the own team is 0.
    int team = 0;
    // Player number within the team; the own player is 0.
    int number = 0;
    // "A" alive, "R" respawning, or "D" dead.
    string status;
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
    // Bullets the tank may still fire.
    int bullets = 6;
    // Turns until the gun can fire.
    int cooldown = 0;
    // Whether the tank carries a mine.
    bool mine = false;
    // Turns until homebase damage starts.
    int burn_start = 0;
    // Turns outside until the camp meter clears.
    int burn_reset = 0;
    // Turns until respawn, or 0.
    int respawn = 0;

    // Whether the player is alive.
    bool alive() const { return status == "A"; }
};

// One bullet line.
struct BulletUpdate {
    // Team that fired the bullet.
    int team = 0;
    // Base-relative pixel x.
    int x = 0;
    // Base-relative pixel y.
    int y = 0;
    // Travel direction.
    string dir = "e";
};

// One newly seen mine.
struct MineUpdate {
    // Base-relative pixel x.
    int x = 0;
    // Base-relative pixel y.
    int y = 0;
    // Turns until armed, or 0 when already armed.
    int arm = 0;
};

// One terrain delta line.
struct TerrainUpdate {
    // Terrain letter: E, D, S, W, L or H.
    char kind = 'E';
    // Changed cells as base-relative positions.
    vector<Pos> cells;
};

// One parsed turn block.
struct TurnUpdate {
    // Current turn, starting at 1.
    int turn = 0;
    // Current round, starting at 0; sent on a round's first turn only.
    optional<int> round;
    // Wins per team, own team first; sent with the round.
    optional<vector<int>> wins;
    // Respawns per team, own team first.
    vector<int> respawns;
    // (sender number, text) from the previous turn.
    vector<pair<int, string>> messages;
    // WARN lines for the previous reply.
    vector<string> warnings;
    // Teams that discovered this bot this turn.
    vector<int> discovered_by;
    // (team, position) for newly discovered enemy bases.
    vector<tuple<int, Pos>> bases;
    // Every player update in the block.
    vector<PlayerUpdate> players;
    // Bullets inside shared panes.
    vector<BulletUpdate> bullets;
    // Mines seen for the first time.
    vector<MineUpdate> mines;
    // Positions of known mines that disappeared.
    vector<Pos> mine_explosions;
    // Terrain delta lines.
    vector<TerrainUpdate> terrain;
};

// Read server blocks and write reply blocks.
class Protocol {
public:
    // Use the given streams, defaulting to standard input and output.
    Protocol(istream& in = cin, ostream& out = cout) : in_(in), out_(out) {}

    // Read the initial block, or return nullopt at end of stream.
    optional<Init> read_init() {
        vector<string> lines;
        if (!read_block(lines)) return nullopt;
        Init init;
        for (const auto& line : lines) {
            auto parts = split(line);
            if (parts.empty()) continue;
            if (parts[0] == "SIZE" && parts.size() >= 3) {
                init.world_w = stoi(parts[1]);
                init.world_h = stoi(parts[2]);
            } else if (parts[0] == "VIEW" && parts.size() >= 3) {
                init.view_w = stoi(parts[1]);
                init.view_h = stoi(parts[2]);
            } else if (parts[0] == "MAX_TURNS" && parts.size() >= 2) {
                init.max_turns = stoi(parts[1]);
            } else if (parts[0] == "BASE" && parts.size() >= 4) {
                init.base = {stoi(parts[2]), stoi(parts[3])};
            }
        }
        return init;
    }

    // Read one turn block, or return nullopt at end of stream.
    optional<TurnUpdate> read_turn() {
        vector<string> lines;
        if (!read_block(lines)) return nullopt;
        TurnUpdate update;
        for (const auto& line : lines) {
            auto parts = split(line);
            if (parts.empty()) continue;
            const string& tag = parts[0];
            if (tag == "TURN" && parts.size() >= 2) {
                update.turn = stoi(parts[1]);
            } else if (tag == "ROUND" && parts.size() >= 2) {
                update.round = stoi(parts[1]);
            } else if (tag == "WINS") {
                auto& wins = update.wins.emplace();
                for (size_t i = 1; i < parts.size(); ++i) {
                    wins.push_back(stoi(parts[i]));
                }
            } else if (tag == "RESPAWNS") {
                for (size_t i = 1; i < parts.size(); ++i) {
                    update.respawns.push_back(stoi(parts[i]));
                }
            } else if (tag == "WARN") {
                update.warnings.push_back(line);
            } else if (tag == "MSG" && parts.size() >= 3) {
                string text = parts[2];
                for (size_t i = 3; i < parts.size(); ++i) text += " " + parts[i];
                update.messages.push_back({stoi(parts[1]), text});
            } else if (tag == "DISCOVERED_BY" && parts.size() >= 2) {
                update.discovered_by.push_back(stoi(parts[1]));
            } else if (tag == "BASE" && parts.size() >= 4) {
                update.bases.emplace_back(stoi(parts[1]),
                                          Pos{stoi(parts[2]), stoi(parts[3])});
            } else if (tag == "PLAYER" && parts.size() >= 15) {
                PlayerUpdate player;
                player.team = stoi(parts[1]);
                player.number = stoi(parts[2]);
                player.status = parts[3];
                player.x = stoi(parts[4]);
                player.y = stoi(parts[5]);
                player.dir = parts[6];
                player.energy = stoi(parts[7]);
                player.shield = stoi(parts[8]);
                player.bullets = stoi(parts[9]);
                player.cooldown = stoi(parts[10]);
                player.mine = parts[11] == "1";
                player.burn_start = stoi(parts[12]);
                player.burn_reset = stoi(parts[13]);
                player.respawn = stoi(parts[14]);
                update.players.push_back(player);
            } else if (tag == "BULLET" && parts.size() >= 5) {
                BulletUpdate bullet;
                bullet.team = stoi(parts[1]);
                bullet.x = stoi(parts[2]);
                bullet.y = stoi(parts[3]);
                bullet.dir = parts[4];
                update.bullets.push_back(bullet);
            } else if (tag == "MINE" && parts.size() >= 4) {
                update.mines.push_back(
                    {stoi(parts[1]), stoi(parts[2]), stoi(parts[3])});
            } else if (tag == "MINE_EXPLODE" && parts.size() >= 3) {
                update.mine_explosions.push_back(
                    {stoi(parts[1]), stoi(parts[2])});
            } else if (tag == "TERRAIN" && parts.size() >= 3) {
                TerrainUpdate terrain;
                terrain.kind = parts[1][0];
                for (size_t i = 2; i < parts.size(); ++i) {
                    terrain.cells.push_back(parse_cell(parts[i]));
                }
                update.terrain.push_back(terrain);
            }
        }
        return update;
    }

    // Write one reply block.
    void reply(const string& move, bool fire, const vector<string>& says,
               const vector<string>& debug) {
        out_ << "ACTION " << move << ' ' << (fire ? 1 : 0) << '\n';
        size_t used = 0;
        for (const auto& text : says) {
            string line = single_line(text);
            if (line.empty() || used + line.size() > kMaxSayBytes) continue;
            used += line.size();
            out_ << "SAY all " << line << '\n';
        }
        for (const auto& line : debug) out_ << line << '\n';
        out_ << "." << endl;
    }

private:
    // Server limit on the text of all SAY lines in one reply.
    static constexpr size_t kMaxSayBytes = 512;

    // The text on one line with surrounding whitespace removed.
    static string single_line(string text) {
        for (char& c : text) {
            if (c == '\n' || c == '\r') c = ' ';
        }
        size_t first = text.find_first_not_of(" \t\v\f");
        if (first == string::npos) return "";
        size_t last = text.find_last_not_of(" \t\v\f");
        return text.substr(first, last - first + 1);
    }

    // Read lines until the terminating "." line.
    bool read_block(vector<string>& lines) {
        lines.clear();
        string line;
        while (getline(in_, line)) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            if (line == ".") return true;
            lines.push_back(line);
        }
        return false;
    }

    // Split a wire line on ASCII whitespace.
    static vector<string> split(const string& line) {
        istringstream in(line);
        vector<string> parts;
        string part;
        while (in >> part) parts.push_back(part);
        return parts;
    }

    // Parse one "x_y" terrain cell.
    static Pos parse_cell(const string& cell) {
        auto at = cell.find('_');
        return {stoi(cell.substr(0, at)), stoi(cell.substr(at + 1))};
    }

    // Input stream carrying server blocks.
    istream& in_;
    // Output stream receiving reply blocks.
    ostream& out_;
};

} // namespace proboj
