//! Unduhan file biasa (PDF, ZIP, gambar, ...) lewat curl.

use crate::{Result, engine, term};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const EXTENSIONS: &[&str] = &[
    "pdf", "epub", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "json", "xml", "zip",
    "rar", "7z", "gz", "tgz", "xz", "bz2", "tar", "iso", "exe", "msi", "dmg", "pkg", "deb", "rpm",
    "apk", "appimage", "jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "ttf", "otf", "woff2",
];

pub fn is_file_url(url: &str) -> bool {
    file_name(url)
        .rsplit_once('.')
        .is_some_and(|(_, ext)| EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Nama file aman dari bagian terakhir path URL.
fn file_name(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let last = path.split_once('/').map_or("", |(_, p)| p).rsplit('/').next().unwrap_or("");
    let clean: String = percent_decode(last)
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .take(120)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        return "unduhan".into();
    }
    // Nama perangkat yang dicadangkan Windows.
    let stem = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
    let numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.ends_with(|c: char| c.is_ascii_digit());
    if numbered || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) {
        return format!("_{clean}");
    }
    clean.to_string()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |j: usize| b.get(j).and_then(|c| (*c as char).to_digit(16));
        if let (b'%', Some(hi), Some(lo)) = (b[i], hex(i + 1), hex(i + 2)) {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Jangan menimpa file yang sudah ada: `a.pdf` -> `a (1).pdf`.
fn unique(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

pub fn fetch(url: &str, dir: &Path) -> Result<()> {
    let curl = engine::find_in_path("curl").ok_or("Butuh curl untuk mengunduh file biasa.")?;
    let name = file_name(url);
    println!("{}", term::bold(&name));
    let temp = dir.join(format!("{name}.{}.part", std::process::id()));
    let result = transfer(&curl, url, &temp).and_then(|content_type| {
        let wants_page = name.ends_with(".html") || name.ends_with(".htm") || !name.contains('.');
        if content_type.starts_with("text/html") && !wants_page {
            return Err("Link ini membuka halaman web, bukan file.".into());
        }
        let dest = unique(dir, &name);
        fs::rename(&temp, &dest).map_err(|e| format!("File tidak bisa disimpan: {e}"))?;
        Ok(dest)
    });
    match result {
        Ok(dest) => {
            term::success(&dest.display().to_string());
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&temp);
            Err(e)
        }
    }
}

fn transfer(curl: &Path, url: &str, temp: &Path) -> Result<String> {
    let out = Command::new(curl)
        .args(["-q", "-fL", "--globoff", "--proto", "=http,https", "--retry", "3"])
        .args(["--connect-timeout", "20", "--progress-bar", "-w", "%{content_type}", "-o"])
        .arg(temp)
        .args(["--url", url])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("curl tidak bisa dijalankan: {e}"))?;
    if !out.status.success() {
        return Err("File gagal diunduh.".into());
    }
    // Server boleh mengirim file kosong; curl lalu tidak membuat file.
    if !temp.exists() {
        fs::write(temp, b"").map_err(|e| format!("File tidak bisa disimpan: {e}"))?;
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_plain_files() {
        assert!(is_file_url("https://a.com/x/Laporan.PDF?dl=1"));
        assert!(!is_file_url("https://www.youtube.com/watch?v=a.pdf"));
        assert!(!is_file_url("https://a.com/video.mp4"));
        assert!(!is_file_url("https://contoh.zip"));
    }

    #[test]
    fn makes_safe_names() {
        assert_eq!(file_name("https://a.com/buku%20saya.pdf"), "buku saya.pdf");
        assert_eq!(file_name("https://a.com/..%2F..%5Cx.exe"), "_.._x.exe");
        assert_eq!(file_name("https://a.com/con.txt"), "_con.txt");
        assert_eq!(file_name("https://a.com/"), "unduhan");
        assert_eq!(file_name("https://a.com/100%.txt"), "100%.txt");
    }
}
