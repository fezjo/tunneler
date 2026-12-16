/// A monotonic reading for the bot overlay's timings. A wasm build has no std
/// clock, so its front-end installs one.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub struct Clock(std::time::Instant);

#[cfg(not(target_arch = "wasm32"))]
impl Clock {
    pub fn now() -> Clock {
        Clock(std::time::Instant::now())
    }

    pub fn us(self) -> u32 {
        self.0.elapsed().as_micros().min(u128::from(u32::MAX)) as u32
    }
}

#[cfg(target_arch = "wasm32")]
static NOW_US: std::sync::OnceLock<fn() -> u64> = std::sync::OnceLock::new();

/// Installs the microsecond clock the wasm build measures bot work with.
#[cfg(target_arch = "wasm32")]
pub fn set_clock(now_us: fn() -> u64) {
    let _ = NOW_US.set(now_us);
}

#[cfg(target_arch = "wasm32")]
fn now_us() -> u64 {
    NOW_US.get().copied().map_or(0, |now| now())
}

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy)]
pub struct Clock(u64);

#[cfg(target_arch = "wasm32")]
impl Clock {
    pub fn now() -> Clock {
        Clock(now_us())
    }

    pub fn us(self) -> u32 {
        now_us().saturating_sub(self.0).min(u64::from(u32::MAX)) as u32
    }
}
