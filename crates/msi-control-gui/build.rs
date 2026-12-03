use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/app_icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let res_obj = out_dir.join("app_icon.o");
        let status = Command::new("windres")
            .args(["app.rc", "-O", "coff", "-o"])
            .arg(&res_obj)
            .status();
        match status {
            Ok(st) if st.success() => {
                println!("cargo:rustc-link-arg={}", res_obj.display());
            }
            Ok(st) => {
                println!("cargo:warning=windres exited with {st}; .exe icon skipped");
            }
            Err(e) => {
                println!("cargo:warning=windres not found ({e}); .exe icon skipped");
            }
        }
    }
}
