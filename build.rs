use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for path in ["assets/RustLook.ico", "assets/app.rc"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let file = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let root =
            PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
        let mut candidates: Vec<_> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join("x64/rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        candidates.sort();
        let rc = candidates.pop().unwrap_or_else(|| PathBuf::from("rc.exe"));
        let file = out.join("app.res");
        assert!(Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&file)
            .arg("assets/app.rc")
            .status()
            .expect("Install the Windows SDK")
            .success());
        file
    } else {
        let file = out.join("app.o");
        assert!(Command::new("x86_64-w64-mingw32-windres")
            .args(["-i", "assets/app.rc", "-O", "coff", "-o"])
            .arg(&file)
            .status()
            .unwrap()
            .success());
        file
    };
    println!("cargo:rustc-link-arg={}", file.display());
}
