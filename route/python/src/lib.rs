use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

use ::tunneler_route::{CellCost, Planner};

type RouteTuple = (Vec<(i32, i32)>, u64, u64);

/// Route planner over a serialized pixel grid.
///
/// `max_prices` (default 2) is the number of price levels whose block data is
/// cached. If the bot alternates more price levels, raise it with
/// `set_max_prices`; otherwise switches outside the cache rebuild cold block
/// data and lose the warm-route speed. Only dirt and stone are incremental;
/// water, base walls and other solid changes need a new planner.
#[pyclass]
struct RoutePlanner {
    inner: Planner,
}

#[pymethods]
impl RoutePlanner {
    #[new]
    #[pyo3(signature = (data, max_prices=None))]
    fn new(data: Vec<u8>, max_prices: Option<usize>) -> PyResult<Self> {
        let mut inner =
            Planner::from_bytes(&data).map_err(|e| PyValueError::new_err(e.to_string()))?;
        inner.set_max_prices(max_prices.unwrap_or(::tunneler_route::DEFAULT_MAX_PRICES));
        Ok(RoutePlanner { inner })
    }

    fn max_prices(&self) -> usize {
        self.inner.max_prices()
    }

    /// Keep block data for `max_prices` price levels.
    ///
    /// Raise this if the bot alternates more than the default two prices,
    /// otherwise every switch rebuilds cold block data. Each cached block keeps
    /// one cell-cost row per source portal.
    fn set_max_prices(&mut self, max_prices: usize) {
        self.inner.set_max_prices(max_prices);
    }

    fn portal_count(&self) -> usize {
        self.inner.portal_count()
    }

    fn size(&self) -> (usize, usize) {
        (self.inner.width(), self.inner.height())
    }

    /// Route from `start` to `goal`.
    ///
    /// Returns `(cells, turns, energy)` or `None`. `energy` is on the protocol's
    /// `0..1000` scale.
    #[pyo3(signature = (start, goal, price, weight=1))]
    fn route(
        &mut self,
        start: (i32, i32),
        goal: (i32, i32),
        price: u64,
        weight: u64,
    ) -> Option<RouteTuple> {
        self.inner
            .route_weighted(start, goal, price, weight)
            .map(|r| (r.path, r.turns, r.energy))
    }

    /// Local window toward `global_path`.
    ///
    /// Returns `(cells, turns, energy)` or `None`. `energy` is on the protocol's
    /// `0..1000` scale.
    #[pyo3(signature = (start, price, global_path, radius, weight=1))]
    fn window(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: Vec<(i32, i32)>,
        radius: i32,
        weight: u64,
    ) -> Option<RouteTuple> {
        self.inner
            .window_weighted(start, price, &global_path, radius, weight)
            .map(|w| (w.path, w.turns, w.energy))
    }

    /// Local window with extra costs or blocked cells.
    ///
    /// `costs` entries are `(x, y, None)` for blocked or `(x, y, extra)` for a
    /// cell that costs extra. Returns `(cells, turns, energy)` or `None`.
    #[pyo3(signature = (start, price, global_path, radius, costs, weight=1))]
    fn window_costs(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: Vec<(i32, i32)>,
        radius: i32,
        costs: Vec<(i32, i32, Option<u32>)>,
        weight: u64,
    ) -> Option<RouteTuple> {
        let costs: Vec<((i32, i32), CellCost)> = costs
            .into_iter()
            .map(|(x, y, cost)| {
                (
                    (x, y),
                    match cost {
                        Some(extra) => CellCost::Extra(extra),
                        None => CellCost::Blocked,
                    },
                )
            })
            .collect();
        self.inner
            .window_weighted_costs(start, price, &global_path, radius, weight, &costs)
            .map(|w| (w.path, w.turns, w.energy))
    }

    /// Exact `(turns, energy)` of `path`; energy is on the `0..1000` scale.
    fn path_cost(&self, path: Vec<(i32, i32)>, price: u64) -> (u64, u64) {
        self.inner.path_cost(&path, price)
    }

    fn update_terrain_dig(&mut self, cells: Vec<(i32, i32)>) -> PyResult<()> {
        self.inner
            .update_terrain_dig(&cells)
            .map_err(PyValueError::new_err)
    }

    /// [`RoutePlanner::update_terrain_dig`] that keeps cached block rows.
    ///
    /// Digging only opens the map, so a cached block cost can only overestimate
    /// and no route becomes impassable. The returned route may cost more than a
    /// fresh planner would find; correct locally with `window`.
    fn update_terrain_dig_keep_blocks(&mut self, cells: Vec<(i32, i32)>) -> PyResult<()> {
        self.inner
            .update_terrain_dig_keep_blocks(&cells)
            .map_err(PyValueError::new_err)
    }

    /// Turn cells into permanent stone. The caller re-plans when
    /// `route_valid` returns false for the current route.
    fn update_terrain_stone(&mut self, cells: Vec<(i32, i32)>) -> PyResult<()> {
        self.inner
            .update_terrain_stone(&cells)
            .map_err(PyValueError::new_err)
    }

    /// Whether every consecutive pair of `path` is still a legal fine edge.
    fn route_valid(&self, path: Vec<(i32, i32)>) -> bool {
        self.inner.route_valid(&path)
    }
}

#[pymodule]
fn tunneler_route(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<RoutePlanner>()?;
    Ok(())
}
