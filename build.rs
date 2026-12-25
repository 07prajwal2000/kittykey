use std::{env, path::Path, path::PathBuf, process::Command};

/// `WINDRES`, else one on PATH.
fn windres() -> PathBuf {
    if let Some(p) = env::var_os("WINDRES") {
        return p.into();
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .map(|dir| dir.join("windres.exe"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| "windres.exe".into())
}

fn main() {
    // Watching the directory picks up kittykey.ico when it first appears.
    for p in ["app.rc", "app.manifest", "assets"] {
        println!("cargo:rerun-if-changed={p}");
    }
    println!("cargo:rerun-if-env-changed=WINDRES");
    let obj = Path::new(&env::var("OUT_DIR").unwrap()).join("app.o");
    let exe = windres();
    let mut cmd = Command::new(&exe);
    cmd.args(["-O", "coff", "-i", "app.rc", "-o"]).arg(&obj);
    // windres runs gcc to preprocess, which sits next to it. Only for this child:
    // that gcc on cargo's PATH would break linking.
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        let path = env::var_os("PATH").unwrap_or_default();
        let dirs = std::iter::once(dir.to_path_buf()).chain(env::split_paths(&path));
        cmd.env("PATH", env::join_paths(dirs).expect("bad PATH"));
    }
    if !Path::new("assets/kittykey.ico").exists() {
        cmd.arg("-DNO_ICON");
    }
    assert!(cmd.status().expect("windres not found: set WINDRES to its full path (see README)").success());
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}
