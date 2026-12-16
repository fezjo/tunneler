#include "lib/cpp/botlib.hpp"

using namespace std;
using namespace proboj;

// Walk a ring around the base, return to recharge when the energy would not
// cover the way home, and route around a 7 px enemy radius.
class Cinimal : public Bot {
public:
    Cinimal()
        : ring_{{ {-250, -150}, {250, -150}, {250, 150}, {-250, 150},
                  {0, -200}, {350, 0}, {0, 200}, {-350, 0} }} {}

protected:
    void decide() override {
        if (!me_.alive) return;

        Pos goal;
        if (low() || (recharging_ && me_.energy < 1000)) {
            recharging_ = true;
            goal = {0, 0};
        } else {
            recharging_ = false;
            goal = next_ring();
        }
        uint64_t price = recharging_ ? 1000 : 2;

        bool stale = long_path_.empty() || turn_ % 8 == 1 ||
                     !route_valid(long_path_) || cheb(long_path_.back(), goal) > 12;
        if (stale) {
            auto found = route(goal, price);
            if (found) long_path_ = found->path;
        }

        short_path_.clear();
        auto costs = danger_costs();
        if (!costs.empty() && !long_path_.empty()) {
            auto found = window(long_path_, price, 96, 1, costs);
            if (found) short_path_ = found->path;
        }

        string direction = step_along(short_path_.empty() ? long_path_ : short_path_);
        act(direction, is_digging(pos(), direction) && !recharging_);
        dbg_text("cinimal");
    }

private:
    bool low() {
        auto home = route({0, 0}, 1000);
        double retreat_energy = home ? 50 + home->energy * 1.05 : 0;
        return me_.energy < min(300.0, retreat_energy);
    }

    Pos next_ring() {
        const Pos& point = ring_[ring_at_];
        if (cheb(pos(), point) <= 12 || turn_ - ring_turn_ >= 80) {
            ring_at_ = (ring_at_ + 1) % ring_.size();
            ring_turn_ = turn_;
        }
        return clamp_to_bounds(ring_[ring_at_]);
    }

    // Every cell within 7 px of a near enemy costs extra to enter.
    vector<CellCost> danger_costs() const {
        vector<CellCost> costs;
        for (const auto& [name, enemy] : living_enemies_) {
            (void)name;
            if (!enemy.alive) continue;
            if (cheb(enemy.pos(), pos()) > 96 + 7) continue;
            for (int dy = -7; dy <= 7; ++dy) {
                for (int dx = -7; dx <= 7; ++dx) {
                    if (cheb({dx, dy}, {0, 0}) <= 7) {
                        costs.push_back({{enemy.x + dx, enemy.y + dy}, 10000000});
                    }
                }
            }
        }
        return costs;
    }

    array<Pos, 8> ring_;
    size_t ring_at_ = 0;
    int ring_turn_ = 0;
    vector<Pos> long_path_;
    vector<Pos> short_path_;
    bool recharging_ = false;
};

int main() {
    Cinimal().run();
    return 0;
}
