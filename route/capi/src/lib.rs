//! C ABI for the Rust route planner.
//!
//! Callers must pass valid pointers and buffers; the C++ wrapper owns that
//! contract.
#![allow(clippy::missing_safety_doc)]

use std::ptr;
use std::slice;

use tunneler_route::{CellCost, Planner};

#[repr(C)]
pub struct RoutePlanner {
    inner: Planner,
}

unsafe fn planner<'a>(ptr: *mut RoutePlanner) -> Option<&'a mut Planner> {
    if ptr.is_null() {
        return None;
    }
    Some(&mut (*ptr).inner)
}

unsafe fn cells(ptr: *const i32, count: usize) -> Vec<(i32, i32)> {
    if ptr.is_null() {
        return Vec::new();
    }
    slice::from_raw_parts(ptr, count * 2)
        .chunks_exact(2)
        .map(|pair| (pair[0], pair[1]))
        .collect()
}

unsafe fn write_path(out: *mut i32, capacity: usize, path: &[(i32, i32)]) -> bool {
    if out.is_null() || capacity < path.len() {
        return false;
    }
    for (i, &(x, y)) in path.iter().enumerate() {
        *out.add(i * 2) = x;
        *out.add(i * 2 + 1) = y;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_new(
    data: *const u8,
    len: usize,
    max_prices: usize,
) -> *mut RoutePlanner {
    if data.is_null() || len == 0 {
        return ptr::null_mut();
    }
    let bytes = slice::from_raw_parts(data, len);
    let Ok(mut inner) = Planner::from_bytes(bytes) else {
        return ptr::null_mut();
    };
    if max_prices > 0 {
        inner.set_max_prices(max_prices);
    }
    Box::into_raw(Box::new(RoutePlanner { inner }))
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_free(ptr: *mut RoutePlanner) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr));
    }
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_set_max_prices(ptr: *mut RoutePlanner, max_prices: usize) {
    if let Some(planner) = planner(ptr) {
        planner.set_max_prices(max_prices);
    }
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_route(
    ptr: *mut RoutePlanner,
    sx: i32,
    sy: i32,
    gx: i32,
    gy: i32,
    price: u64,
    weight: u64,
    out: *mut i32,
    capacity: usize,
    out_turns: *mut u64,
    out_energy: *mut u64,
) -> usize {
    let Some(planner) = planner(ptr) else {
        return 0;
    };
    let Some(route) = planner.route_weighted((sx, sy), (gx, gy), price, weight) else {
        return 0;
    };
    if write_path(out, capacity, &route.path) {
        if !out_turns.is_null() {
            *out_turns = route.turns;
        }
        if !out_energy.is_null() {
            *out_energy = route.energy;
        }
    }
    route.path.len()
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_window(
    ptr: *mut RoutePlanner,
    sx: i32,
    sy: i32,
    price: u64,
    global: *const i32,
    global_len: usize,
    radius: i32,
    weight: u64,
    costs: *const i32,
    cost_count: usize,
    out: *mut i32,
    capacity: usize,
    out_turns: *mut u64,
    out_energy: *mut u64,
) -> usize {
    let Some(planner) = planner(ptr) else {
        return 0;
    };
    let global_path = cells(global, global_len);
    if global_path.is_empty() {
        return 0;
    }
    let mut overlay = Vec::with_capacity(cost_count);
    if !costs.is_null() {
        for chunk in slice::from_raw_parts(costs, cost_count * 3).chunks_exact(3) {
            let cost = if chunk[2] < 0 {
                CellCost::Blocked
            } else {
                CellCost::Extra(chunk[2] as u32)
            };
            overlay.push(((chunk[0], chunk[1]), cost));
        }
    }
    let Some(window) =
        planner.window_weighted_costs((sx, sy), price, &global_path, radius, weight, &overlay)
    else {
        return 0;
    };
    if write_path(out, capacity, &window.path) {
        if !out_turns.is_null() {
            *out_turns = window.turns;
        }
        if !out_energy.is_null() {
            *out_energy = window.energy;
        }
    }
    window.path.len()
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_update_dig(
    ptr: *mut RoutePlanner,
    cells_ptr: *const i32,
    count: usize,
    keep_blocks: i32,
) -> i32 {
    let Some(planner) = planner(ptr) else {
        return -1;
    };
    let cells = cells(cells_ptr, count);
    let result = if keep_blocks != 0 {
        planner.update_terrain_dig_keep_blocks(&cells)
    } else {
        planner.update_terrain_dig(&cells)
    };
    if result.is_ok() {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_update_stone(
    ptr: *mut RoutePlanner,
    cells_ptr: *const i32,
    count: usize,
) -> i32 {
    let Some(planner) = planner(ptr) else {
        return -1;
    };
    let cells = cells(cells_ptr, count);
    if planner.update_terrain_stone(&cells).is_ok() {
        0
    } else {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn tunneler_route_valid(
    ptr: *mut RoutePlanner,
    path: *const i32,
    len: usize,
) -> i32 {
    let Some(planner) = planner(ptr) else {
        return 0;
    };
    if planner.route_valid(&cells(path, len)) {
        1
    } else {
        0
    }
}
