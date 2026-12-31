//! Mencari, memasang, dan memeriksa alat luar: yt-dlp, ffmpeg, runtime JavaScript, curl.

use crate::{Result, sha256, term};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";

/// (nama di yt-dlp, nama program). Dibutuhkan yt-dlp untuk YouTube.
const JS_RUNTIMES: [(&str, &str); 4] =
    [("deno", "deno"), ("node", "node"), ("quickjs", "qjs"), ("bun", "bun")];

fn home() -> PathBuf {
    match std::env::var_os("YOINK_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().unwrap_or_default().join(".yoink"),
    }
}

fn managed() -> PathBuf {
    home().join("bin").join(format!("yt-dlp{}", std::env::consts::EXE_SUFFIX))
}

pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

pub fn has_ffmpeg() -> bool {
    find_in_path("ffmpeg").is_some() && find_in_path("ffprobe").is_some()
}

pub fn js_runtimes() -> Vec<&'static str> {
    JS_RUNTIMES.iter().filter(|(_, exe)| find_in_path(exe).is_some()).map(|(name, _)| *name).collect()
}

fn existing() -> Option<PathBuf> {
    let managed = managed();
    if managed.is_file() { Some(managed) } else { find_in_path("yt-dlp") }
}

/// yt-dlp yang siap pakai; dipasang otomatis pada pemakaian pertama.
pub fn ytdlp() -> Result<PathBuf> {
    match existing() {
        Some(path) => Ok(path),
        None => {
            println!("Pemakaian pertama: memasang mesin pengunduh yt-dlp...");
            install()
        }
    }
}

fn asset(os: &str, arch: &str, musl: bool) -> Result<&'static str> {
    Ok(match (os, arch, musl) {
        ("windows", "x86_64", _) => "yt-dlp.exe",
        ("windows", "aarch64", _) => "yt-dlp_arm64.exe",
        ("windows", "x86", _) => "yt-dlp_x86.exe",
        ("macos", ..) => "yt-dlp_macos",
        ("linux", "x86_64", false) => "yt-dlp_linux",
        ("linux", "x86_64", true) => "yt-dlp_musllinux",
        ("linux", "aarch64", false) => "yt-dlp_linux_aarch64",
        ("linux", "aarch64", true) => "yt-dlp_musllinux_aarch64",
        _ => return Err(format!("Tidak ada yt-dlp siap pakai untuk {os}/{arch}. Pasang yt-dlp sendiri lalu coba lagi.")),
    })
}

/// Alpine dkk. Diperiksa saat jalan karena binary Yoink sendiri bisa statis.
fn is_musl_system() -> bool {
    let arch = std::env::consts::ARCH;
    let glibc = ["/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1"];
    Path::new(&format!("/lib/ld-musl-{arch}.so.1")).exists()
        && !glibc.iter().any(|p| Path::new(p).exists())
}

fn expected_hash<'a>(sums: &'a str, asset: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == asset && hash.len() == 64).then_some(hash)
    })
}

/// Unduh rilis resmi terbaru, cocokkan SHA-256, baru gantikan yang lama.
pub fn install() -> Result<PathBuf> {
    let target = managed();
    let dir = target.parent().ok_or("Folder pemasangan tidak valid.")?;
    fs::create_dir_all(dir).map_err(|e| format!("{} tidak bisa dibuat: {e}", dir.display()))?;
    let temp = dir.join(format!("yt-dlp-{}.tmp", std::process::id()));
    let result = install_to(&temp, &target);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    term::success(&format!("yt-dlp {} siap.", version(&target).unwrap_or_default()));
    Ok(target)
}

fn install_to(temp: &Path, target: &Path) -> Result<()> {
    let asset = asset(std::env::consts::OS, std::env::consts::ARCH, is_musl_system())?;
    let io = |e: std::io::Error| format!("yt-dlp gagal dipasang: {e}");

    https_get(&format!("{RELEASE}/SHA2-256SUMS"), temp, false)?;
    let sums = fs::read_to_string(temp).map_err(io)?;
    let want = expected_hash(&sums, asset).ok_or(format!("Checksum untuk {asset} tidak ditemukan."))?;

    https_get(&format!("{RELEASE}/{asset}"), temp, true)?;
    let got = sha256::hex_digest(fs::File::open(temp).map_err(io)?).map_err(io)?;
    if !got.eq_ignore_ascii_case(want) {
        return Err("Checksum yt-dlp tidak cocok, file dibuang. Coba lagi: yoink update".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(temp, fs::Permissions::from_mode(0o755)).map_err(io)?;
    }
    fs::rename(temp, target).map_err(io)
}

fn https_get(url: &str, dest: &Path, progress: bool) -> Result<()> {
    let mut cmd = if let Some(curl) = find_in_path("curl") {
        let mut c = Command::new(curl);
        c.args(["-q", "-fL", "--proto", "=https", "--retry", "3", "--connect-timeout", "20"]);
        c.arg(if progress { "--progress-bar" } else { "-sS" });
        c.arg("-o").arg(dest).arg(url);
        c
    } else if let Some(wget) = find_in_path("wget") {
        let mut c = Command::new(wget);
        c.arg("-q").arg("-O").arg(dest).arg(url);
        c
    } else {
        return Err("Butuh curl atau wget untuk memasang yt-dlp.".into());
    };
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("yt-dlp gagal diunduh dari GitHub. Periksa koneksi internet.".into()),
        Err(e) => Err(format!("Pengunduh tidak bisa dijalankan: {e}")),
    }
}

fn version(path: &Path) -> Option<String> {
    let out = Command::new(path).arg("--version").stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn ffmpeg_hint() -> &'static str {
    match std::env::consts::OS {
        "windows" => "winget install Gyan.FFmpeg",
        "macos" => "brew install ffmpeg",
        _ => "sudo apt install ffmpeg (atau dnf/pacman/apk)",
    }
}

pub fn js_hint() -> &'static str {
    match std::env::consts::OS {
        "windows" => "winget install DenoLand.Deno",
        "macos" => "brew install deno",
        _ => "lihat https://deno.com",
    }
}

pub fn doctor() {
    match existing() {
        Some(p) => match version(&p) {
            Some(v) => term::success(&format!("yt-dlp {v} ({})", p.display())),
            None => term::warn(&format!("yt-dlp rusak ({}). Jalankan: yoink update", p.display())),
        },
        None => term::warn("yt-dlp belum ada. Terpasang otomatis saat unduhan pertama, atau: yoink update"),
    }
    if has_ffmpeg() {
        term::success("ffmpeg");
    } else {
        term::warn(&format!("ffmpeg tidak ada: MP3 dan YouTube resolusi tinggi tidak bisa. {}", ffmpeg_hint()));
    }
    let js = js_runtimes();
    if js.is_empty() {
        term::warn(&format!("Runtime JavaScript tidak ada: YouTube bisa gagal. {}", js_hint()));
    } else {
        term::success(&format!("Runtime JavaScript: {}", js.join(", ")));
    }
    if find_in_path("curl").is_some() {
        term::success("curl");
    } else {
        term::warn("curl tidak ada: file biasa (PDF, ZIP, gambar) tidak bisa diunduh.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_asset_per_platform() {
        assert_eq!(asset("windows", "x86_64", false).unwrap(), "yt-dlp.exe");
        assert_eq!(asset("macos", "aarch64", false).unwrap(), "yt-dlp_macos");
        assert_eq!(asset("linux", "x86_64", true).unwrap(), "yt-dlp_musllinux");
        assert!(asset("linux", "riscv64", false).is_err());
    }

    #[test]
    fn matches_checksum_by_exact_name() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let sums = format!("{a}  yt-dlp.exe\n{b}  yt-dlp\n");
        assert_eq!(expected_hash(&sums, "yt-dlp"), Some(b.as_str()));
        assert_eq!(expected_hash(&sums, "yt-dlp_macos"), None);
    }
}
