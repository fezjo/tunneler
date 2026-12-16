#pragma once

// C++ wrapper around the Rust route planner's C ABI. Bot code uses RoutePlanner,
// Route and CellCost.

#include <cstdint>
#include <cstdlib>
#include <optional>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#include "pos.hpp"

#ifdef _WIN32
#include <windows.h>
#else
#include <dlfcn.h>
#endif

using namespace std;

namespace proboj {

// A route and its exact cost.
struct Route {
    // Cells from start to goal, inclusive.
    vector<Pos> path;
    // Whole turns needed for the route, rounded up.
    uint64_t turns = 0;
    // Normalized energy cost on the protocol's 0..1000 scale.
    uint64_t energy = 0;
};

// A dynamic cost attached to one cell. A negative cost makes the cell
// blocked; an extra cost is added when the cell is entered.
struct CellCost {
    // Cell to change.
    Pos pos;
    // Extra planner cost added when entering the cell; blocked when negative.
    int extra = 0;
};

// Runtime wrapper around the Rust route planner (libtunneler_route_capi).
class RoutePlanner {
public:
    RoutePlanner() = default;
    RoutePlanner(const RoutePlanner&) = delete;
    RoutePlanner& operator=(const RoutePlanner&) = delete;
    ~RoutePlanner() { close(); }

    // Load the shared library and build a planner from a TUNMAP01 dump.
    // Searches TUNNELER_ROUTE_LIB, then the route/ directory under the working
    // directory. Returns false when the library or planner cannot be loaded.
    bool open(const vector<uint8_t>& data, int max_prices = 3) {
        close();
        vector<string> names;
#ifdef _WIN32
        names = {"tunneler_route_capi.dll"};
#elif defined(__APPLE__)
        names = {"libtunneler_route_capi.dylib"};
#else
        names = {"libtunneler_route_capi.so"};
#endif
        vector<string> paths;
        if (const char* env = getenv("TUNNELER_ROUTE_LIB")) paths.push_back(env);
        for (const auto& name : names) {
            paths.push_back("route/capi/" + name);
            paths.push_back("route/target/release/" + name);
            paths.push_back("route/target/debug/" + name);
        }
#ifdef _WIN32
        for (auto& path : paths) {
            for (char& c : path) c = c == '/' ? '\\' : c;
        }
#endif

        for (const auto& path : paths) {
            lib_ = load_library(path);
            if (lib_) break;
        }
        if (!lib_) return false;

        new_ = symbol<NewFn>("tunneler_route_new");
        free_ = symbol<FreeFn>("tunneler_route_free");
        route_ = symbol<RouteFn>("tunneler_route_route");
        window_ = symbol<WindowFn>("tunneler_route_window");
        dig_ = symbol<UpdateFn>("tunneler_route_update_dig");
        stone_ = symbol<StoneFn>("tunneler_route_update_stone");
        valid_ = symbol<ValidFn>("tunneler_route_valid");
        if (!new_ || !free_ || !route_ || !window_ || !dig_ || !stone_ ||
            !valid_) {
            close();
            return false;
        }

        planner_ = new_(data.data(), data.size(), max_prices);
        return planner_ != nullptr;
    }

    // Whether the planner is loaded.
    bool ok() const { return planner_ != nullptr; }

    // Global route to goal. Returns nullopt when no route exists.
    // The returned Route carries whole turns and normalized (0..1000) energy.
    optional<Route> route(Pos start, Pos goal, uint64_t price,
                           uint64_t weight = 1) {
        if (!planner_) return nullopt;
        uint64_t turns = 0;
        uint64_t energy = 0;
        constexpr size_t initial = 8192;
        vector<int32_t> out(initial * 2);
        size_t len = route_(planner_, start.x, start.y, goal.x, goal.y, price,
                            weight, out.data(), initial, &turns, &energy);
        if (len == 0) return nullopt;
        if (len > initial) {
            out.resize(len * 2);
            len = route_(planner_, start.x, start.y, goal.x, goal.y, price,
                         weight, out.data(), len, &turns, &energy);
            if (len == 0) return nullopt;
        }
        Route result;
        result.turns = turns;
        result.energy = energy;
        for (size_t i = 0; i < len; ++i) {
            result.path.push_back({out[i * 2], out[i * 2 + 1]});
        }
        return result;
    }

    // Local window toward a global route. Returns nullopt when the search finds
    // no route. The returned Route carries whole turns and normalized energy.
    optional<Route> window(Pos start, uint64_t price, const vector<Pos>& global,
                            int radius, uint64_t weight,
                            const vector<CellCost>& costs) {
        if (!planner_ || global.empty()) return nullopt;
        vector<int32_t> flat;
        flat.reserve(global.size() * 2);
        for (const auto& cell : global) {
            flat.push_back(cell.x);
            flat.push_back(cell.y);
        }
        vector<int32_t> overlay;
        overlay.reserve(costs.size() * 3);
        for (const auto& cost : costs) {
            overlay.push_back(cost.pos.x);
            overlay.push_back(cost.pos.y);
            overlay.push_back(cost.extra);
        }

        uint64_t turns = 0;
        uint64_t energy = 0;
        constexpr size_t initial = 8192;
        vector<int32_t> out(initial * 2);
        size_t len = window_(planner_, start.x, start.y, price, flat.data(),
                             global.size(), radius, weight,
                             overlay.empty() ? nullptr : overlay.data(),
                             costs.size(), out.data(), initial, &turns, &energy);
        if (len == 0) return nullopt;
        if (len > initial) {
            out.resize(len * 2);
            len = window_(planner_, start.x, start.y, price, flat.data(),
                          global.size(), radius, weight,
                          overlay.empty() ? nullptr : overlay.data(),
                          costs.size(), out.data(), len, &turns, &energy);
            if (len == 0) return nullopt;
        }
        Route result;
        result.turns = turns;
        result.energy = energy;
        for (size_t i = 0; i < len; ++i) {
            result.path.push_back({out[i * 2], out[i * 2 + 1]});
        }
        return result;
    }

    // Apply dirt -> empty cells. keep_blocks keeps cached block rows.
    // Returns false when the planner rejects the update.
    bool update_dig(const vector<Pos>& cells, bool keep_blocks) {
        if (!planner_ || cells.empty()) return true;
        return dig_(planner_, flat(cells).data(), cells.size(),
                    keep_blocks ? 1 : 0) == 0;
    }

    // Apply permanent stone cells. Returns false when the planner rejects them.
    bool update_stone(const vector<Pos>& cells) {
        if (!planner_ || cells.empty()) return true;
        return stone_(planner_, flat(cells).data(), cells.size()) == 0;
    }

    // Whether every step of a path is still passable.
    bool valid(const vector<Pos>& path) {
        if (!planner_ || path.empty()) return false;
        return valid_(planner_, flat(path).data(), path.size()) != 0;
    }

private:
    // C ABI function signatures.
    using NewFn = void* (*)(const uint8_t*, size_t, size_t);
    using FreeFn = void (*)(void*);
    using RouteFn = size_t (*)(void*, int32_t, int32_t, int32_t, int32_t, uint64_t,
                               uint64_t, int32_t*, size_t, uint64_t*, uint64_t*);
    using WindowFn = size_t (*)(void*, int32_t, int32_t, uint64_t, const int32_t*,
                                size_t, int32_t, uint64_t, const int32_t*, size_t,
                                int32_t*, size_t, uint64_t*, uint64_t*);
    using UpdateFn = int (*)(void*, const int32_t*, size_t, int32_t);
    using StoneFn = int (*)(void*, const int32_t*, size_t);
    using ValidFn = int (*)(void*, const int32_t*, size_t);

    // Flatten cells into interleaved x, y pairs for the C ABI.
    static vector<int32_t> flat(const vector<Pos>& cells) {
        vector<int32_t> out;
        out.reserve(cells.size() * 2);
        for (const auto& cell : cells) {
            out.push_back(cell.x);
            out.push_back(cell.y);
        }
        return out;
    }

    // Load a shared library by path.
    static void* load_library(const string& path) {
#ifdef _WIN32
        return static_cast<void*>(LoadLibraryA(path.c_str()));
#else
        return dlopen(path.c_str(), RTLD_NOW);
#endif
    }

    // Unload a shared library.
    static void free_library(void* lib) {
#ifdef _WIN32
        FreeLibrary(static_cast<HMODULE>(lib));
#else
        dlclose(lib);
#endif
    }

    // Resolve one symbol from the loaded library.
    template <typename T>
    T symbol(const char* name) {
#ifdef _WIN32
        return reinterpret_cast<T>(
            GetProcAddress(static_cast<HMODULE>(lib_), name));
#else
        return reinterpret_cast<T>(dlsym(lib_, name));
#endif
    }

    // Free the planner and unload the library.
    void close() {
        if (planner_ && free_) free_(planner_);
        planner_ = nullptr;
        if (lib_) free_library(lib_);
        lib_ = nullptr;
        new_ = nullptr;
        free_ = nullptr;
        route_ = nullptr;
        window_ = nullptr;
        dig_ = nullptr;
        stone_ = nullptr;
        valid_ = nullptr;
    }

    // Loaded shared library handle.
    void* lib_ = nullptr;
    // Planner object owned by the Rust library.
    void* planner_ = nullptr;
    // C ABI entry points.
    NewFn new_ = nullptr;
    FreeFn free_ = nullptr;
    RouteFn route_ = nullptr;
    WindowFn window_ = nullptr;
    UpdateFn dig_ = nullptr;
    StoneFn stone_ = nullptr;
    ValidFn valid_ = nullptr;
};

} // namespace proboj
