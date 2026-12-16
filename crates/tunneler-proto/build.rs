use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The sources both the server and the browser's wasm compile into the sim. A
/// stale artifact carries an older fingerprint, so a client sees it before the
/// mismatch turns into diverging matches. Test code does not change behaviour,
/// so a trailing `mod tests { ... }` and `tests.rs` files stay out of it.
const SHARED_SOURCES: [&str; 4] = [
    "crates/tunneler-core/src",
    "crates/tunneler-proto/proto",
    "crates/tunneler-proto/src",
    "crates/tunneler-room/src",
];

fn main() {
    prost_build::compile_protos(&["proto/tunneler.proto"], &["proto"]).unwrap();
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../..");
    let mut files = Vec::new();
    for dir in SHARED_SOURCES {
        collect(&root.join(dir), &mut files);
    }
    files.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for file in &files {
        let name = file.strip_prefix(&root).unwrap_or(file);
        let name = name.to_string_lossy().replace('\\', "/");
        for byte in name.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        let source = fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        let shipped = source.split("\nmod tests {").next().unwrap();
        for byte in shipped.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("build_id.rs");
    fs::write(
        out,
        format!("pub const SIM_BUILD: &str = \"{hash:016x}\";\n"),
    )
    .unwrap();
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files);
        } else if path.file_name().is_some_and(|name| name != "tests.rs") {
            files.push(path);
        }
    }
}
