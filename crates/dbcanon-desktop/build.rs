//! SAFETY: build scripts run single-threaded before Cargo invokes rustc, so mutating PATH here cannot race with worker threads.
fn main() {
    println!("cargo:rerun-if-env-changed=DBCANON_TOOLCHAIN_BIN");
    println!("cargo:rerun-if-env-changed=GOV_TOOLCHAIN_BIN");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=AR");
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut paths = std::env::split_paths(&path).collect::<Vec<_>>();
    let mut toolchain = Vec::new();
    if let Some(extra) = std::env::var_os("DBCANON_TOOLCHAIN_BIN")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("GOV_TOOLCHAIN_BIN").filter(|value| !value.is_empty()))
    {
        toolchain.push(std::path::PathBuf::from(extra));
    }
    for key in ["WINDRES", "CC", "AR"] {
        if let Some(value) = std::env::var_os(key) {
            if let Some(parent) = std::path::Path::new(&value).parent() {
                toolchain.push(parent.to_path_buf());
            }
        }
    }
    for dir in toolchain {
        paths.insert(0, dir);
    }
    let path = std::env::join_paths(paths).expect("invalid PATH");
    unsafe { std::env::set_var("PATH", path) };
    tauri_build::build()
}
