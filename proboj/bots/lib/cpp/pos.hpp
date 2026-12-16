#pragma once

namespace proboj {

// Base-relative pixel position. Directions step by one pixel.
struct Pos {
    // Horizontal offset from the base centre; grows east.
    int x = 0;
    // Vertical offset from the base centre; grows south.
    int y = 0;

    bool operator==(const Pos& other) const {
        return x == other.x && y == other.y;
    }

    bool operator!=(const Pos& other) const { return !(*this == other); }

    bool operator<(const Pos& other) const {
        return x < other.x || (x == other.x && y < other.y);
    }

    // Component-wise sum, used for one-pixel direction steps.
    Pos operator+(const Pos& other) const {
        return {x + other.x, y + other.y};
    }
};

} // namespace proboj
