//! Lists the files of the built interface so that they become part of the program.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() { collect(&path, files) } else { files.push(path) }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let built = root.join("ui/dist");
    println!("cargo::rerun-if-changed=build.rs");
    // Watching something that does not exist would rebuild everything every time.
    let watched = if built.exists() { "ui/dist" } else { "ui" };
    if root.join(watched).exists() {
        println!("cargo::rerun-if-changed={watched}");
    }

    let mut files = Vec::new();
    collect(&built, &mut files);
    files.sort();
    let mut code = String::from("static FILES: &[(&str, &[u8])] = &[\n");
    for file in &files {
        let name = file.strip_prefix(&built).unwrap().to_str().expect("plain names").replace('\\', "/");
        writeln!(code, "    ({name:?}, include_bytes!({:?})),", file.to_str().expect("plain names")).unwrap();
    }
    code.push_str("];\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("assets.rs"), code).unwrap();
}
