use super::*;

pub(crate) fn default_name(id: u32, slot: usize) -> String {
    if slot == 0 {
        format!("PLAYER {id}")
    } else {
        format!("PLAYER {id} {}", slot + 1)
    }
}
fn clean(name: &str) -> String {
    let plain: String = name.chars().filter(|c| !c.is_control()).collect();
    plain.trim().chars().take(MAX_NAME).collect()
}
pub(crate) fn clean_name(name: &str, id: u32, slot: usize) -> String {
    let cleaned = clean(name);
    if cleaned.is_empty() {
        default_name(id, slot)
    } else {
        cleaned
    }
}

/// A seat name not already in `used`, suffixing duplicates with `-2`, `-3`, ...
pub(crate) fn unique_name(name: &str, used: &mut Vec<String>) -> String {
    let base = clean(name);
    let base = if base.is_empty() {
        "BOT".to_string()
    } else {
        base
    };
    if !used.contains(&base) {
        used.push(base.clone());
        return base;
    }
    let unique = (2..)
        .map(|i| format!("{base}-{i}"))
        .find(|candidate| !used.contains(candidate))
        .expect("an endless range has a free name");
    used.push(unique.clone());
    unique
}
/// Nanoseconds since the Unix epoch, or 0 if the clock is before it.
pub fn now_nanos() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        (js_sys::Date::now() * 1_000_000.0) as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
    }
}
pub(crate) fn random_token() -> String {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).expect("the OS has no randomness");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
pub(crate) fn time_rng() -> Pcg32 {
    Pcg32::new(now_nanos())
}
pub fn random_room_code() -> String {
    let mut rng = Pcg32::new(now_nanos());
    let alphabet = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    (0..4)
        .map(|_| alphabet[rng.below(alphabet.len() as u32) as usize] as char)
        .collect()
}
/// Room codes are case-insensitive, so `abc` and `ABC` name the same room. A
/// code is 1 to 32 letters, digits, `-` or `_`.
pub fn normalize_code(code: &str) -> Option<String> {
    let code = code.trim().to_ascii_uppercase();
    let valid = (1..=32).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    valid.then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_room_codes_are_already_normalized() {
        for _ in 0..500 {
            let code = random_room_code();
            assert_eq!(normalize_code(&code), Some(code));
        }
    }

    #[test]
    fn names_have_no_control_characters() {
        assert_eq!(clean_name("a\n.\nINPUTS 0", 1, 0), "a.INPUTS 0");
        assert_eq!(clean_name("\t\n", 1, 0), "PLAYER 1");
        assert_eq!(unique_name("x\ry", &mut Vec::new()), "xy");
    }

    #[test]
    fn room_codes_are_case_insensitive() {
        assert_eq!(normalize_code("abc").as_deref(), Some("ABC"));
        assert_eq!(normalize_code(" AbC ").as_deref(), Some("ABC"));
    }

    #[test]
    fn room_codes_are_short_and_plain() {
        assert_eq!(normalize_code(""), None);
        assert_eq!(normalize_code("has space"), None);
        assert_eq!(normalize_code("a/b"), None);
        assert_eq!(normalize_code(&"A".repeat(33)), None);
    }
}
