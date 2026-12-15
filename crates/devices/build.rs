//! Bundles the device definitions (`definitions/<brand>/<device>.rhai`) into the binary as static
//! text: generates `$OUT_DIR/bundled_devices.rs` with
//! `BUNDLED: &[(path below definitions/, script)]`, the vendors' base modules
//! (`<vendor>/base/*.rhai`) as `BUNDLED_BASE`, and `BUNDLED_INDEX`: the index fields of every
//! script (`model`, `zigbee_model`, fingerprints) read from its text, a JSON array per script in
//! `BUNDLED`'s order. An index field that isn't a literal fails the build.

use std::fmt::Write;
use std::path::{Path, PathBuf};

#[path = "src/registry/literal/mod.rs"]
mod literal;

/// `*.rhai` files below `dir` and the directories visited, sorted.
fn scan(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut files, mut dirs, mut todo) = (vec![], vec![], vec![dir.to_path_buf()]);
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        dirs.push(d);
        for path in rd.filter_map(|e| e.ok().map(|e| e.path())) {
            if path.is_dir() {
                todo.push(path);
            } else if path.extension().is_some_and(|e| e == "rhai") {
                files.push(path);
            }
        }
    }
    files.sort();
    (files, dirs)
}

/// Generates `$OUT_DIR/bundled_devices.rs`.
fn main() {
    // read at run time: a compile-time `env!` would bake in the directory the build script was
    // first compiled in (e.g. `target/package/..` of `cargo publish`), and Cargo reuses it
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let dir = &Path::new(&manifest_dir).join("definitions");
    let (files, dirs) = scan(dir);
    // re-run when a script or brand folder is added / removed (directories) or changed (files)
    for d in &dirs {
        println!("cargo:rerun-if-changed={}", d.display());
    }
    let name = |path: &Path| {
        path.strip_prefix(dir)
            .expect("below definitions/")
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    };
    // `<vendor>/base/*.rhai` are modules the vendor's scripts import, not definitions
    let is_base = |name: &str| name.split('/').nth(1) == Some("base");
    let mut out = String::from(
        "/// Device definitions bundled from `definitions/` at build time: `(path below definitions/, script)`.\npub static BUNDLED: &[(&str, &str)] = &[\n",
    );
    let mut base = String::from(
        "/// Base modules bundled from `definitions/<vendor>/base/` (`import \"name\";`): `(path below definitions/, script)`.\npub static BUNDLED_BASE: &[(&str, &str)] = &[\n",
    );
    let mut index = String::from("[");
    let mut not_literal = vec![];
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = name(path);
        if !is_base(&name) {
            let text = std::fs::read_to_string(path).expect("reading a definition script");
            match literal::index_json(&text) {
                Ok(json) if index.len() > 1 => write!(index, ",{json}").expect("write"),
                Ok(json) => index.push_str(&json),
                Err(e) => not_literal.push(format!(
                    "  definitions/{name}:{}: {}",
                    e.line(&text),
                    e.reason
                )),
            }
        }
        let target = if is_base(&name) { &mut base } else { &mut out };
        writeln!(
            target,
            "    ({name:?}, include_str!({:?})),",
            path.display().to_string()
        )
        .expect("write");
    }
    if !not_literal.is_empty() {
        eprintln!(
            "The index fields of a definition (model, zigbee_model, fingerprint, the white labels' \
             fingerprint) must be literals, read without running the script:\n{}",
            not_literal.join("\n")
        );
        std::process::exit(1);
    }
    index.push(']');
    out.push_str("];\n");
    base.push_str("];\n");
    out.push_str(&base);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let index_file = out_dir.join("bundled_index.json");
    std::fs::write(&index_file, index).expect("writing bundled_index.json");
    writeln!(
        out,
        "/// The index fields of the bundled definitions (`registry::literal`): a JSON array per script of `BUNDLED`.\npub static BUNDLED_INDEX: &str = include_str!({:?});",
        index_file.display().to_string()
    )
    .expect("write");
    std::fs::write(out_dir.join("bundled_devices.rs"), out).expect("writing bundled_devices.rs");
}
