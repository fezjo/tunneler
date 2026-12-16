/// Whether a tile code blocks movement.
pub(crate) fn solid_of(code: u8) -> bool {
    matches!(code, 3 | 4 | 6..=8) || code >= 12
}

/// Whether a tile code is diggable dirt.
pub(crate) fn dirt_of(code: u8) -> bool {
    matches!(code, 1 | 2)
}

/// Whether a tile code is lava.
pub(crate) fn lava_of(code: u8) -> bool {
    matches!(code, 9..=11)
}

#[derive(Clone)]
pub struct Dump {
    pub w: usize,
    pub h: usize,
    pub start: (i32, i32),
    pub goal: (i32, i32),
    pub tiles: Vec<u8>,
    pub shapes: [Vec<(i32, i32)>; 8],
}

/// Reads a little-endian `u32` at `at`, failing when the slice is too short.
fn u32_at(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "truncated dump".to_string())
}

/// Reads a little-endian `i32` at `at`.
fn i32_at(data: &[u8], at: usize) -> Result<i32, String> {
    u32_at(data, at).map(|v| v as i32)
}

/// Parses a TUNMAP01 dump into its dimensions, endpoints, tiles and dig shapes.
pub fn parse_dump(data: &[u8]) -> Result<Dump, String> {
    if data.len() < 32 || &data[..8] != b"TUNMAP01" {
        return Err("not a TUNMAP01 dump".to_string());
    }
    let w = u32_at(data, 8)? as usize;
    let h = u32_at(data, 12)? as usize;
    let start = (i32_at(data, 16)?, i32_at(data, 20)?);
    let goal = (i32_at(data, 24)?, i32_at(data, 28)?);
    let at = 8 + 24;
    let tiles = data
        .get(at..at + w * h)
        .ok_or_else(|| "truncated tiles".to_string())?
        .to_vec();
    let mut at = at + w * h;
    let mut shapes: [Vec<(i32, i32)>; 8] = std::array::from_fn(|_| Vec::new());
    for shape in shapes.iter_mut() {
        let count = u32_at(data, at)? as usize;
        at += 4;
        for _ in 0..count {
            let px = data.get(at).copied().ok_or("truncated shape")? as i8;
            let py = data.get(at + 1).copied().ok_or("truncated shape")? as i8;
            at += 3;
            shape.push((px as i32, py as i32));
        }
    }
    Ok(Dump {
        w,
        h,
        start,
        goal,
        tiles,
        shapes,
    })
}
