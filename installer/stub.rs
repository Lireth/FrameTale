//! FrameTale 单文件安装程序（自解压 stub）。
//!
//! 这个程序不依赖任何第三方 crate：它在自己的 exe 末尾读取一段追加的载荷，
//! 解包到临时目录后调用其中的 `install.ps1`，最后清理临时文件。
//!
//! 载荷格式（打包脚本 `installer/build-package.ps1` 生成）：
//! ```text
//! [entry]*
//! entry := u16 name_len | name(utf8) | u64 size | bytes
//! 文件尾：b"FTALE-PAY-1" | u64 payload_offset | u64 payload_len
//! ```

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::process::Command;

const MAGIC: &[u8; 11] = b"FTALE-PAY-1";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("FrameTale Video Editor 安装程序");
        println!("用法：FrameTaleSetup.exe [-NoLaunch] [-Silent]");
        return;
    }

    if let Err(error) = run(&args) {
        eprintln!("安装失败：{error}");
        pause();
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("无法定位安装程序：{error}"))?;
    let (offset, length) = read_trailer(&exe)?;

    let temp = std::env::temp_dir().join(format!("FrameTaleSetup-{}", std::process::id()));
    if temp.exists() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    std::fs::create_dir_all(&temp).map_err(|error| format!("无法创建临时目录：{error}"))?;

    println!("FrameTale Video Editor 安装程序");
    println!("正在解压到 {} …", temp.display());
    extract(&exe, offset, length, &temp)?;

    let script = temp.join("install.ps1");
    if !script.is_file() {
        return Err("安装包不完整：缺少 install.ps1".to_string());
    }

    let status = Command::new("powershell.exe")
        .arg("-NoProfile")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&script)
        .args(args)
        .current_dir(&temp)
        .status()
        .map_err(|error| format!("无法启动安装脚本：{error}"))?;

    let _ = std::fs::remove_dir_all(&temp);

    if status.success() {
        println!("安装程序结束。");
        Ok(())
    } else {
        Err(format!("安装脚本返回失败（{:?}）", status.code()))
    }
}

/// 读取文件尾的载荷索引。
fn read_trailer(exe: &PathBuf) -> Result<(u64, u64), String> {
    let mut file = File::open(exe).map_err(|error| format!("无法打开自身：{error}"))?;
    let size = file
        .metadata()
        .map_err(|error| format!("无法读取自身信息：{error}"))?
        .len();
    if size < 27 {
        return Err("安装程序不完整".to_string());
    }
    file.seek(SeekFrom::End(-27))
        .map_err(|error| format!("无法读取载荷索引：{error}"))?;

    let mut magic = [0u8; 11];
    file.read_exact(&mut magic)
        .map_err(|error| format!("无法读取载荷标记：{error}"))?;
    if &magic != MAGIC {
        return Err("这个文件不是完整的 FrameTale 安装包".to_string());
    }

    let mut buffer = [0u8; 16];
    file.read_exact(&mut buffer)
        .map_err(|error| format!("无法读取载荷长度：{error}"))?;
    let offset = u64::from_le_bytes(buffer[0..8].try_into().unwrap());
    let length = u64::from_le_bytes(buffer[8..16].try_into().unwrap());

    if offset.saturating_add(length) > size {
        return Err("安装包损坏：载荷越界".to_string());
    }
    Ok((offset, length))
}

/// 解包载荷到目标目录。
fn extract(exe: &PathBuf, offset: u64, length: u64, target: &PathBuf) -> Result<(), String> {
    let mut file = File::open(exe).map_err(|error| format!("无法打开自身：{error}"))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|error| format!("无法定位载荷：{error}"))?;

    let mut remaining = length;
    while remaining > 0 {
        let mut name_len_bytes = [0u8; 2];
        read_exact(&mut file, &mut name_len_bytes, &mut remaining)?;
        let name_len = u16::from_le_bytes(name_len_bytes) as usize;

        let mut name_bytes = vec![0u8; name_len];
        read_exact(&mut file, &mut name_bytes, &mut remaining)?;
        let name = String::from_utf8(name_bytes).map_err(|_| "文件名编码无效".to_string())?;
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(format!("非法的文件名：{name}"));
        }

        let mut size_bytes = [0u8; 8];
        read_exact(&mut file, &mut size_bytes, &mut remaining)?;
        let size = u64::from_le_bytes(size_bytes);

        let mut content = vec![0u8; size as usize];
        read_exact(&mut file, &mut content, &mut remaining)?;

        let path = target.join(&name);
        let mut out =
            File::create(&path).map_err(|error| format!("无法写入 {name}：{error}"))?;
        out.write_all(&content)
            .map_err(|error| format!("无法写入 {name}：{error}"))?;
    }

    Ok(())
}

fn read_exact(file: &mut File, buffer: &mut [u8], remaining: &mut u64) -> Result<(), String> {
    if *remaining < buffer.len() as u64 {
        return Err("安装包损坏：载荷不完整".to_string());
    }
    file.read_exact(buffer)
        .map_err(|error| format!("读取载荷失败：{error}"))?;
    *remaining -= buffer.len() as u64;
    Ok(())
}

/// 双击运行时保留窗口，便于看到错误信息。
fn pause() {
    if std::env::var_os("FRAMETALE_SETUP_NO_PAUSE").is_some() {
        return;
    }
    println!("按回车键关闭…");
    let _ = std::io::stdin().read_line(&mut String::new());
}
