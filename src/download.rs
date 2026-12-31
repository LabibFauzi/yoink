//! Menjalankan yt-dlp dan menerjemahkan keluarannya.

use crate::cli::{Options, host};
use crate::{Result, engine, term};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Tools {
    ffmpeg: bool,
    js: Vec<&'static str>,
}

fn is_site(url: &str, domains: &[&str]) -> bool {
    let h = host(url);
    domains.iter().any(|d| h == *d || h.strip_suffix(d).is_some_and(|p| p.ends_with('.')))
}

fn is_tiktok(url: &str) -> bool {
    is_site(url, &["tiktok.com", "douyin.com"])
}

fn is_youtube(url: &str) -> bool {
    is_site(url, &["youtube.com", "youtu.be"])
}

/// Situs seperti TikTok menyediakan dua versi: stream pemutar yang bersih dan versi
/// "download" yang ditempeli logo. Ambil yang bersih; sisanya hanya cadangan.
fn format_selector(url: &str, o: &Options, ffmpeg: bool) -> String {
    if o.audio {
        // Trek audio terpisah di TikTok hanyalah lagu latar, bukan suara videonya.
        return if is_tiktok(url) { "b/ba" } else { "ba/b" }.into();
    }
    let mut clean = String::from("[format_note!*=?watermark]");
    if is_tiktok(url) {
        clean.push_str("[format_id!^=?download]");
    }
    if ffmpeg {
        format!("bv*{clean}+ba/b{clean}/bv*+ba/b")
    } else {
        format!("b{clean}/b")
    }
}

/// Urutan pilihan format. Bawaannya mengutamakan H.264 + AAC karena H.265 butuh codec
/// berbayar di Windows. Di atas 1080p H.264 jarang ada, jadi resolusi didahulukan.
fn sort_order(o: &Options) -> String {
    // `res` memakai sisi terpendek, jadi video vertikal 1080x1920 tetap dihitung 1080p.
    let res = o.max_res.map_or("res".to_string(), |r| format!("res:{r}"));
    if o.best || o.max_res.is_some_and(|r| r > 1080) {
        format!("lang,{res},fps,hdr:12,vcodec:h264,acodec:aac")
    } else {
        format!("lang,vcodec:h264,{res},fps,hdr:12,acodec:aac")
    }
}

fn is_hevc(vcodec: &str) -> bool {
    ["h265", "hevc", "hev1", "hvc1", "bytevc1"].iter().any(|c| vcodec.starts_with(c))
}

fn build_args(url: &str, o: &Options, tools: &Tools) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    let mut add = |items: &[&str]| a.extend(items.iter().map(OsString::from));

    add(&["--ignore-config", "--encoding", "utf-8", "--color", "never"]);
    for js in &tools.js {
        add(&["--js-runtimes", js]);
    }
    if let Some(browser) = &o.cookies {
        add(&["--cookies-from-browser", browser]);
    }
    add(&[if o.playlist { "--yes-playlist" } else { "--no-playlist" }]);
    if o.verbose {
        add(&["--verbose"]);
    }
    if o.list {
        add(&["--list-formats"]);
    } else {
        add(&["-f", &format_selector(url, o, tools.ffmpeg)]);
        add(&["-S", &sort_order(o)]);
        if o.audio && tools.ffmpeg {
            add(&["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
        } else if !o.audio {
            add(&["--merge-output-format", "mp4/mkv"]);
        }
        // Resolusi dan codec ikut di nama supaya versi lain dari video yang sama tidak
        // dianggap "sudah diunduh", dan mode audio tidak menyentuh videonya.
        let name = if o.audio {
            "%(title).150B [%(id)s audio].%(ext)s"
        } else {
            "%(title).150B [%(id)s %(resolution)s %(vcodec.:4)s].%(ext)s"
        };
        add(&["-N", "4", "-o", name]);
        add(&["--progress", "--newline", "--progress-delta", "0.2"]);
        add(&[
            "--progress-template",
            "download:YOINK-P|%(progress.downloaded_bytes)s|%(progress.total_bytes,progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s",
            "--progress-template",
            "postprocess:YOINK-M|",
            "--print",
            "before_dl:YOINK-T|%(title)s",
            "--print",
            "after_move:YOINK-D|%(format_id)s|%(vcodec)s|%(resolution)s|%(format_note)s|%(filepath)s",
        ]);
        a.push("-P".into());
        a.push(o.out.clone().into());
    }
    a.extend(o.extra.iter().cloned());
    a.push("--".into());
    a.push(url.into());
    a
}

#[derive(Debug, PartialEq)]
enum Event<'a> {
    Title(&'a str),
    Progress { done: f64, total: Option<f64>, speed: Option<f64>, eta: Option<f64> },
    Processing,
    Done { id: &'a str, vcodec: &'a str, resolution: &'a str, note: &'a str, path: &'a str },
    Other(&'a str),
}

fn parse_event(line: &str) -> Event<'_> {
    let line = line.trim_end();
    if let Some(title) = line.strip_prefix("YOINK-T|") {
        return Event::Title(title);
    }
    if line.starts_with("YOINK-M|") {
        return Event::Processing;
    }
    if let Some(rest) = line.strip_prefix("YOINK-P|") {
        let mut n = rest.split('|').map(|v| v.parse::<f64>().ok());
        let mut next = || n.next().flatten();
        return Event::Progress {
            done: next().unwrap_or(0.0),
            total: next().filter(|t| *t > 0.0),
            speed: next(),
            eta: next(),
        };
    }
    if let Some(rest) = line.strip_prefix("YOINK-D|") {
        let f: Vec<_> = rest.splitn(5, '|').collect();
        if let [id, vcodec, resolution, note, path] = f[..] {
            return Event::Done { id, vcodec, resolution, note, path };
        }
    }
    Event::Other(line)
}

fn progress_line(done: f64, total: Option<f64>, speed: Option<f64>, eta: Option<f64>) -> String {
    let mut s = match total {
        Some(t) => format!("  {} dari {}", term::bar(done, t), term::size(t)),
        None => format!("  {} terunduh", term::size(done)),
    };
    if let Some(v) = speed {
        s += &format!("  {}/s", term::size(v));
    }
    if let Some(e) = eta {
        let e = e as u64;
        s += &format!("  sisa {:02}:{:02}", e / 60, e % 60);
    }
    s
}

/// Saran singkat untuk kegagalan yang umum.
fn hint(errors: &str) -> &'static str {
    let e = errors.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&["drm"]) {
        "Video ini dilindungi DRM dan tidak bisa diunduh."
    } else if has(&["dpapi", "could not copy", "cookie database", "cookies database"]) {
        "Cookie browser tidak terbaca. Tutup browsernya, atau login di Firefox lalu pakai: -c firefox"
    } else if has(&["sign in", "log in", "login", "logged-in", "cookies", "private", "empty media response"]) {
        "Butuh login. Login dulu di browser, lalu tambahkan: -c firefox"
    } else if has(&["unsupported url"]) {
        "Tidak ada video yang dikenali di halaman ini. Kalau ini file biasa, tambahkan: -f"
    } else if has(&["getaddrinfo", "timed out", "resolve host", "connection refused"]) {
        "Periksa koneksi internet lalu coba lagi."
    } else {
        "Situs mungkin berubah. Coba perbarui mesinnya: yoink update"
    }
}

pub fn run(url: &str, o: &Options) -> Result<()> {
    let ytdlp = engine::ytdlp()?;
    let tools = Tools { ffmpeg: engine::has_ffmpeg(), js: engine::js_runtimes() };
    if !tools.ffmpeg && o.audio && !o.list && is_tiktok(url) {
        return Err(format!("Audio TikTok butuh ffmpeg. Pasang: {}", engine::ffmpeg_hint()));
    }
    if !tools.ffmpeg && !o.list {
        let effect = if o.audio { "audio disimpan tanpa konversi MP3" } else { "resolusi bisa lebih rendah" };
        term::warn(&format!("ffmpeg tidak ada, {effect}. Pasang: {}", engine::ffmpeg_hint()));
    }
    if tools.js.is_empty() && is_youtube(url) {
        term::warn(&format!("YouTube butuh runtime JavaScript. Pasang: {}", engine::js_hint()));
    }

    let mut child = Command::new(ytdlp)
        .args(build_args(url, o, &tools))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if o.verbose { Stdio::inherit() } else { Stdio::piped() })
        .spawn()
        .map_err(|e| format!("yt-dlp tidak bisa dijalankan: {e}. Coba: yoink update"))?;

    // stderr dibaca terpisah supaya pipa tidak pernah penuh dan memacetkan yt-dlp.
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let mut status = term::Status::default();
    status.show("  Membaca link...");
    let mut saved = 0;
    let mut reader = BufReader::new(child.stdout.take().ok_or("Keluaran yt-dlp tidak terbaca.")?);
    let mut raw = Vec::new();
    while reader.read_until(b'\n', &mut raw).is_ok_and(|n| n > 0) {
        let line = String::from_utf8_lossy(&raw).into_owned();
        raw.clear();
        match parse_event(&line) {
            Event::Title(title) => {
                status.clear();
                println!("{}", term::bold(title));
            }
            Event::Progress { done, total, speed, eta } => {
                status.show(&progress_line(done, total, speed, eta))
            }
            Event::Processing => status.show("  Memproses..."),
            Event::Done { id, vcodec, resolution, note, path } => {
                status.clear();
                saved += 1;
                let mut path = PathBuf::from(path);
                if !o.audio && !o.best && is_hevc(vcodec) {
                    status.show("  Mengubah ke H.264 supaya bisa diputar di mana saja...");
                    let converted = to_h264(&path, vcodec);
                    status.clear();
                    match converted {
                        Ok(new) => path = new,
                        Err(e) => term::warn(&format!("Video ini H.265 dan mungkin butuh codec tambahan. {e}")),
                    }
                }
                term::success(&path.display().to_string());
                if !o.audio {
                    report_video(url, id, vcodec, resolution, note);
                }
            }
            Event::Other(text) if o.list || o.verbose => {
                status.clear();
                println!("{text}");
            }
            Event::Other(_) => {}
        }
    }
    status.clear();

    let exit = child.wait().map_err(|e| format!("yt-dlp berhenti tidak wajar: {e}"))?;
    let log = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
    let errors: Vec<_> = log.lines().filter(|l| l.starts_with("ERROR:")).collect();
    if exit.success() {
        if saved == 0 && !o.list {
            return Err("Tidak ada yang terunduh dari link ini.".into());
        }
        return Ok(());
    }
    let detail = if errors.is_empty() { log.trim().to_string() } else { errors.join("\n  ") };
    let partial = if saved > 0 { format!("{saved} file tersimpan, sisanya gagal.\n  ") } else { String::new() };
    Err(format!("{partial}{detail}\n  {}", hint(&detail)))
}

/// `x [id 576x1024 h265].mp4` -> `x [id 576x1024 h264].mp4`
fn h264_name(path: &Path, vcodec: &str) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let tag: String = vcodec.chars().take(4).collect();
    let base = stem.strip_suffix(&format!(" {tag}]")).map(|s| format!("{s} h264]"));
    path.with_file_name(format!("{}.mp4", base.unwrap_or(format!("{stem} h264"))))
}

/// Cadangan bila situs hanya menyediakan H.265. File asli dihapus setelah berhasil.
fn to_h264(source: &Path, vcodec: &str) -> Result<PathBuf> {
    let ffmpeg = engine::find_in_path("ffmpeg")
        .ok_or(format!("Pasang ffmpeg agar diubah otomatis: {}", engine::ffmpeg_hint()))?;
    let target = h264_name(source, vcodec);
    let temp = target.with_extension("part.mp4");
    let done = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(source)
        .args(["-map", "0:v:0", "-map", "0:a?", "-c:v", "libx264", "-preset", "veryfast"])
        .args(["-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"])
        .args(["-movflags", "+faststart"])
        .arg(&temp)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !done || std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err("Konversi ke H.264 gagal, file asli tetap disimpan.".into());
    }
    let _ = std::fs::remove_file(source);
    Ok(target)
}

fn report_video(url: &str, id: &str, vcodec: &str, resolution: &str, note: &str) {
    if vcodec == "none" {
        term::warn("Hanya audio yang tersedia. Slideshow foto belum didukung.");
        return;
    }
    if note.to_lowercase().contains("watermark") || (is_tiktok(url) && id.starts_with("download")) {
        term::warn("Versi tanpa watermark tidak tersedia, yang tersimpan mungkin ber-watermark.");
    } else if is_tiktok(url) {
        println!("  {}", term::dim(&format!("{resolution}, tanpa watermark TikTok")));
    } else if resolution != "NA" {
        println!("  {}", term::dim(resolution));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIKTOK: &str = "https://vt.tiktok.com/x/";
    const TOOLS: Tools = Tools { ffmpeg: true, js: Vec::new() };

    fn args(url: &str, o: &Options) -> Vec<String> {
        build_args(url, o, &TOOLS).iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn matches_real_domains_only() {
        assert!(is_tiktok(TIKTOK));
        assert!(!is_tiktok("https://nottiktok.com/x"));
        assert!(!is_tiktok("https://tiktok.com.evil.com/x"));
    }

    #[test]
    fn prefers_clean_stream_and_keeps_fallback() {
        let s = format_selector(TIKTOK, &Options::default(), true);
        let choices: Vec<_> = s.split('/').collect();
        assert!(choices[0].contains("format_note!*=?watermark"));
        assert!(choices[1].contains("format_id!^=?download"));
        assert_eq!(choices.last(), Some(&"b"));
    }

    #[test]
    fn audio_uses_video_sound_on_tiktok() {
        let o = Options { audio: true, ..Default::default() };
        assert_eq!(format_selector(TIKTOK, &o, true), "b/ba");
        assert_eq!(format_selector("https://youtu.be/x", &o, true), "ba/b");
    }

    #[test]
    fn url_is_last_and_never_an_option() {
        let o = Options { extra: vec!["--write-subs".into()], ..Default::default() };
        let a = args(TIKTOK, &o);
        assert_eq!(a[a.len() - 3..], ["--write-subs", "--", TIKTOK]);
    }

    #[test]
    fn quality_and_audio_change_arguments() {
        let a = args(TIKTOK, &Options { max_res: Some(720), ..Default::default() });
        assert!(a.iter().any(|s| s == "lang,vcodec:h264,res:720,fps,hdr:12,acodec:aac"));
        let a = args(TIKTOK, &Options { audio: true, ..Default::default() });
        assert!(a.contains(&"mp3".to_string()) && !a.contains(&"--merge-output-format".to_string()));
    }

    #[test]
    fn prefers_playable_codec_unless_asked_otherwise() {
        let order = |o: Options| sort_order(&o);
        assert!(order(Options::default()).starts_with("lang,vcodec:h264,res,"));
        assert!(order(Options { best: true, ..Default::default() }).starts_with("lang,res,"));
        assert!(order(Options { max_res: Some(1440), ..Default::default() }).starts_with("lang,res:1440,"));
        assert!(is_hevc("h265") && is_hevc("hvc1.1.6.L93") && !is_hevc("avc1.4D401F"));
    }

    #[test]
    fn renames_converted_file() {
        let p = Path::new("d").join("a.b [1 576x1024 hvc1].mp4");
        assert_eq!(h264_name(&p, "hvc1.1.6"), Path::new("d").join("a.b [1 576x1024 h264].mp4"));
        assert_eq!(h264_name(Path::new("lain.mkv"), "h265"), Path::new("lain h264.mp4"));
    }

    #[test]
    fn parses_events() {
        assert_eq!(parse_event("YOINK-T|a | b\r\n"), Event::Title("a | b"));
        assert_eq!(
            parse_event("YOINK-P|50|NA|NA|3"),
            Event::Progress { done: 50.0, total: None, speed: None, eta: Some(3.0) }
        );
        assert_eq!(
            parse_event("YOINK-D|18|avc1|1x2|NA|C:\\a|b.mp4"),
            Event::Done { id: "18", vcodec: "avc1", resolution: "1x2", note: "NA", path: "C:\\a|b.mp4" }
        );
        assert_eq!(parse_event("YOINK-D|rusak"), Event::Other("YOINK-D|rusak"));
    }

    #[test]
    fn hints_common_failures() {
        assert!(hint("ERROR: Sign in to confirm you're not a bot").contains("-c firefox"));
        assert!(hint("ERROR: Unsupported URL: x").contains("-f"));
        assert!(hint("ERROR: HTTP Error 403").contains("yoink update"));
    }
}
