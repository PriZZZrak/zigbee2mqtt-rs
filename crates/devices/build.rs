//! Bundles the device definitions (`definitions/<brand>/<device>.rhai`) into the binary as static
//! text: generates `$OUT_DIR/bundled_devices.rs` with
//! `BUNDLED: &[(path below definitions/, script)]`, the vendors' base modules
//! (`<vendor>/base/*.rhai`) as `BUNDLED_BASE`, and the index of every definition (`model`,
//! `zigbee_model`, fingerprints) read from its script's text, as static data:
//! `BUNDLED_INDEX` (an `IndexEntry` per definition) and `BUNDLED_MODELS` (the model index). An
//! index field that isn't a literal fails the build.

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
    let (mut statics, mut index) = (String::new(), String::new());
    // (lower case modelID, definition number)
    let mut models: Vec<(String, usize)> = vec![];
    let mut not_literal = vec![];
    let (mut scripts, mut definitions) = (0, 0);
    for path in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let name = name(path);
        if !is_base(&name) {
            let text = std::fs::read_to_string(path).expect("reading a definition script");
            let entries = (literal::definitions(&text))
                .map_err(|e| format!("{}: {}", e.line(&text), e.reason))
                .and_then(|d| literal::rust::entries(&d, scripts));
            match entries {
                Ok(entries) => {
                    for entry in entries {
                        models.extend(entry.models.into_iter().map(|m| (m, definitions)));
                        // a static each: one array of all of them makes rustc's const
                        // evaluation use gigabytes of memory
                        writeln!(
                            statics,
                            "static E{definitions}: IndexEntry = {};",
                            entry.code
                        )
                        .expect("write");
                        write!(index, "&E{definitions},").expect("write");
                        definitions += 1;
                    }
                }
                Err(e) => not_literal.push(format!("  definitions/{name}: {e}")),
            }
            scripts += 1;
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
             fingerprint) must be literals with herdsman-converters' fields, read without running \
             the script:\n{}",
            not_literal.join("\n")
        );
        std::process::exit(1);
    }
    out.push_str("];\n");
    base.push_str("];\n");
    out.push_str(&base);
    write!(
        out,
        "/// The index of the bundled definitions (`registry::literal`), in `BUNDLED`'s order.\n\
         pub static BUNDLED_INDEX: &[&IndexEntry] = &[{index}];\n{statics}"
    )
    .expect("write");
    models.sort_unstable();
    models.dedup();
    out.push_str(
        "/// `(lower case modelID, entry of BUNDLED_INDEX)`, sorted: the bundled part of the model index.\n\
         pub static BUNDLED_MODELS: &[(&str, u32)] = &[\n",
    );
    for (model, n) in &models {
        writeln!(out, "    ({}, {n}),", literal::rust::quoted(model)).expect("write");
    }
    out.push_str("];\n");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out_dir.join("bundled_devices.rs"), out).expect("writing bundled_devices.rs");
}
