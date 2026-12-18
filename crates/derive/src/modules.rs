//! [`crate::log_modules`]: the module paths of a crate, read from its `src/` at compile time.

use std::path::Path;

/// The module path of each `.rs` file under `src` (`a.rs` and `a/mod.rs` are `a`, `a/b.rs` is
/// `a::b`, `lib.rs` and `main.rs` the crate root), with the crate's name in front. `src/bin`
/// holds other crates and is skipped.
pub(crate) fn module_paths(src: &Path, krate: &str) -> std::io::Result<Vec<String>> {
    let mut modules = vec![krate.to_string()];
    walk(src, &mut vec![], krate, &mut modules)?;
    modules.sort();
    modules.dedup();
    Ok(modules)
}

fn walk(
    dir: &Path,
    path: &mut Vec<String>,
    krate: &str,
    out: &mut Vec<String>,
) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            if path.is_empty() && name == "bin" {
                continue;
            }
            path.push(name);
            out.push(joined(krate, path));
            walk(&entry.path(), path, krate, out)?;
            path.pop();
        } else if let Some(stem) = name.strip_suffix(".rs") {
            let root = path.is_empty() && (stem == "lib" || stem == "main");
            if stem != "mod" && !root {
                path.push(stem.to_string());
                out.push(joined(krate, path));
                path.pop();
            }
        }
    }
    Ok(())
}

fn joined(krate: &str, path: &[String]) -> String {
    std::iter::once(krate)
        .chain(path.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("::")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_module_paths() {
        let dir = std::env::temp_dir().join(format!("z2m-rs-modules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in [
            "lib.rs",
            "a.rs",
            "b/mod.rs",
            "b/c.rs",
            "bin/tool.rs",
            "notes.md",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        assert_eq!(
            module_paths(&dir, "k").unwrap(),
            ["k", "k::a", "k::b", "k::b::c"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
