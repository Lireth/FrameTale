//! Windows 资源编译：把图标与版本信息写进 exe。
//!
//! 只做一件事：调用 Windows SDK 的 `rc.exe` 把 `assets/app.rc` 编译成 `.res`，
//! 再交给链接器。找不到 `rc.exe` 时只输出警告，不影响构建（只是 exe 没有图标）。

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-env-changed=FRAMETALE_RC");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    let Some(rc) = find_rc() else {
        println!("cargo:warning=未找到 rc.exe，exe 将不包含图标与版本信息");
        return;
    };

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("清单目录"));
    let rc_file = manifest_dir.join("assets").join("app.rc");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("输出目录"));
    let res_file = out_dir.join("frametale.res");

    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .current_dir(manifest_dir.join("assets"))
        .status();

    match status {
        Ok(status) if status.success() && res_file.is_file() => {
            println!("cargo:rustc-link-arg={}", res_file.display());
        }
        Ok(status) => println!("cargo:warning=rc.exe 退出码 {:?}，跳过资源链接", status.code()),
        Err(error) => println!("cargo:warning=调用 rc.exe 失败：{error}"),
    }
}

/// 依次尝试：环境变量 → PATH → Windows Kits 最高版本。
fn find_rc() -> Option<PathBuf> {
    if let Some(from_env) = std::env::var_os("FRAMETALE_RC") {
        let path = PathBuf::from(from_env);
        if path.is_file() {
            return Some(path);
        }
    }

    let from_path = PathBuf::from("rc.exe");
    if Command::new(&from_path)
        .arg("/?")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
    {
        return Some(from_path);
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(var) {
            roots.push(PathBuf::from(base).join("Windows Kits").join("10").join("bin"));
        }
    }

    let mut candidates: Vec<(Vec<u64>, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let candidate = dir.join("x64").join("rc.exe");
            if candidate.is_file() {
                candidates.push((version_key(&dir), candidate));
            }
        }
    }
    candidates.sort_by(|left, right| left.0.cmp(&right.0));
    candidates.pop().map(|(_, path)| path)
}

/// 把 `10.0.26100.0` 这样的目录名变成可排序的数字序列。
fn version_key(dir: &Path) -> Vec<u64> {
    let Some(name) = dir.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    name.split('.')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}
