#![windows_subsystem = "windows"]
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Seek, SeekFrom},
    path::Path,
    process::Command,
};

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(
        hwnd: usize,
        text: *const u16,
        caption: *const u16,
        flags: u32,
    ) -> i32;
}

fn ready(dir: &Path) -> bool {
    [
        "YMCL.exe",
        "portable.txt",
        "resources/blockbench-skin/index.html",
        "resources/blockbench-skin/dist/skin.bundle.js.gz",
        "WebView2/msedgewebview2.exe",
        "WebView2/msedge.dll",
    ]
    .iter()
    .all(|p| dir.join(p).is_file())
}

fn launch() -> Result<i32, Box<dyn std::error::Error>> {
    let exe = env::current_exe()?;
    let root = exe.parent().ok_or("Missing portable folder")?;
    let runtime = root.join(".Axolotl/runtime");
    fs::create_dir_all(&runtime)?;
    let digest = env!("YMCL_ZIP_SHA256");
    let app = runtime.join(&digest[..24]);
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(runtime.join("extract.lock"))?;
    lock.lock()?;
    if !ready(&app) {
        let stage = tempfile::Builder::new()
            .prefix("stage-")
            .tempdir_in(&runtime)?;
        let mut input = fs::File::open(&exe)?;
        let offset =
            input.seek(SeekFrom::End(-env!("YMCL_ZIP_LEN").parse::<i64>()?))?;
        let mut hash = Sha256::new();
        io::copy(&mut input, &mut hash)?;
        if format!("{:X}", hash.finalize()) != digest {
            return Err("安装文件损坏，请重新下载 YMCL.exe".into());
        }
        let mut archive = zip::ZipArchive::with_config(
            zip::read::Config {
                archive_offset: zip::read::ArchiveOffset::Known(offset),
            },
            input,
        )?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let path = entry.enclosed_name().ok_or("Invalid archive path")?;
            let relative = path.strip_prefix("YMCL")?;
            if entry.is_dir() || relative.starts_with(".Axolotl") {
                continue;
            }
            if !entry.is_file() {
                return Err("Unexpected file type".into());
            }
            let dest = stage.path().join(relative);
            fs::create_dir_all(dest.parent().ok_or("Invalid path")?)?;
            io::copy(&mut entry, &mut fs::File::create_new(dest)?)?;
        }
        if !ready(stage.path()) {
            return Err("启动文件不完整".into());
        }
        if app.try_exists()? {
            let backup = tempfile::Builder::new()
                .prefix("incomplete-")
                .tempdir_in(&runtime)?
                .keep();
            fs::rename(&app, backup.join("runtime"))?;
        }
        fs::rename(stage.path(), &app)?;
    }
    drop(lock);
    let status = Command::new(app.join("YMCL.exe"))
        .current_dir(root)
        .args(env::args_os().skip(1))
        .status()?;
    Ok(status.code().unwrap_or(1))
}
fn main() {
    let code = match launch() {
        Ok(0) => return,
        Ok(code) => {
            show_error(&format!(
                "启动器异常退出 ({code:#x})。请检查 .Axolotl 中的启动日志。"
            ));
            code
        }
        Err(e) => {
            show_error(&format!(
                "启动失败，请检查文件完整性和所在目录的写入权限。\n{e}"
            ));
            1
        }
    };
    std::process::exit(code);
}
fn show_error(message: &str) {
    if let Ok(exe) = env::current_exe() {
        let _ = fs::write(
            exe.with_file_name(".Axolotl").join("launcher-error.log"),
            message,
        );
    }
    let text: Vec<_> = message.encode_utf16().chain([0]).collect();
    let title: Vec<_> = "璇玑之境".encode_utf16().chain([0]).collect();
    // Both NUL-terminated UTF-16 buffers outlive this synchronous call.
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), 16);
    }
}
