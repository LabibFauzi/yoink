use crate::Result;
use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Yoink - pengunduh video ringan (YouTube, TikTok tanpa watermark, Instagram, dan lainnya)
Video disimpan sebagai MP4 H.264 yang bisa diputar di hampir semua perangkat.

PEMAKAIAN
  yoink                    Mode interaktif: tempel link, pilih kualitas
  yoink [OPSI] <LINK>...   Unduh satu atau banyak link
  yoink update             Pasang/perbarui mesin pengunduh (yt-dlp)
  yoink doctor             Periksa kelengkapan alat

OPSI
  -a, --audio              Ambil audio saja (MP3)
  -q, --quality <ANGKA>    Batas resolusi, misalnya 1080, 720, 480
  -b, --best               Resolusi tertinggi apa pun codec-nya (mungkin butuh codec tambahan)
  -o, --out <FOLDER>       Folder tujuan (bawaan: Downloads/Yoink)
  -i, --input <FILE>       Baca daftar link dari file, satu link per baris
  -p, --playlist           Unduh seluruh playlist dari link video yang ada di playlist
  -c, --cookies <BROWSER>  Pakai login dari browser: firefox, chrome, edge, brave, safari
  -f, --file               Unduh link apa adanya sebagai file biasa
  -l, --list               Tampilkan format yang tersedia, tanpa mengunduh
  -v, --verbose            Tampilkan pesan lengkap dari yt-dlp
  -h, --help               Bantuan ini
  -V, --version            Versi
  --                       Semua argumen sesudahnya diteruskan ke yt-dlp

CONTOH
  yoink https://vt.tiktok.com/xxxx/
  yoink -q 720 \"https://www.youtube.com/watch?v=xxxx\"
  yoink -a -i daftar.txt
  yoink -c firefox https://www.instagram.com/reel/xxxx/
  yoink \"https://youtu.be/xxxx\" -- --write-subs --sub-langs id
";

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub urls: Vec<String>,
    pub out: PathBuf,
    pub audio: bool,
    pub max_res: Option<u32>,
    pub best: bool,
    pub playlist: bool,
    pub cookies: Option<String>,
    pub force_file: bool,
    pub list: bool,
    pub verbose: bool,
    pub extra: Vec<OsString>,
}

#[derive(Debug)]
pub enum Action {
    Help,
    Version,
    Update,
    Doctor,
    Download(Options),
}

pub fn parse(args: impl Iterator<Item = OsString>) -> Result<Action> {
    let mut args = args;
    let mut o = Options::default();
    let mut out = None;
    let mut from_file = false;
    let mut first = true;

    while let Some(raw) = args.next() {
        let arg = raw.to_string_lossy().into_owned();
        // `--opsi=nilai` setara dengan `--opsi nilai`.
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(OsString::from(v))),
            _ => (arg.clone(), None),
        };
        let takes_value = matches!(
            name.as_str(),
            "-q" | "--quality" | "-o" | "--out" | "-i" | "--input" | "-c" | "--cookies"
        );
        if inline.is_some() && !takes_value {
            return Err(format!("Opsi tidak dikenal: {arg}"));
        }
        let mut value = || {
            inline
                .clone()
                .or_else(|| args.next())
                .filter(|v| !v.is_empty())
                .ok_or(format!("Opsi {name} butuh nilai."))
        };
        match name.as_str() {
            "update" if first => return Ok(Action::Update),
            "doctor" if first => return Ok(Action::Doctor),
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "-a" | "--audio" => o.audio = true,
            "-b" | "--best" => o.best = true,
            "-p" | "--playlist" => o.playlist = true,
            "-f" | "--file" => o.force_file = true,
            "-l" | "--list" => o.list = true,
            "-v" | "--verbose" => o.verbose = true,
            "-q" | "--quality" => {
                let v = value()?.to_string_lossy().into_owned();
                let n = v.trim_end_matches(['p', 'P']).parse().ok().filter(|n| *n > 0);
                o.max_res = Some(n.ok_or(format!("Kualitas tidak valid: {v}"))?);
            }
            "-o" | "--out" => out = Some(PathBuf::from(value()?)),
            "-c" | "--cookies" => o.cookies = Some(value()?.to_string_lossy().into_owned()),
            "-i" | "--input" => {
                let path = PathBuf::from(value()?);
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| format!("{} tidak bisa dibaca: {e}", path.display()))?;
                o.urls.extend(parse_list(&text)?);
                from_file = true;
            }
            "--" => {
                o.extra.extend(args.by_ref());
                break;
            }
            s if s.starts_with('-') => return Err(format!("Opsi tidak dikenal: {s}")),
            s => o.urls.push(normalize_url(s)?),
        }
        first = false;
    }
    if from_file && o.urls.is_empty() {
        return Err("Daftar link kosong.".into());
    }
    o.out = out.unwrap_or_else(default_out);
    Ok(Action::Download(o))
}

fn default_out() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Downloads").join("Yoink")
}

fn parse_list(text: &str) -> Result<Vec<String>> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(normalize_url)
        .collect()
}

/// Terima `tiktok.com/...` tanpa skema, tolak yang jelas bukan link web.
pub fn normalize_url(input: &str) -> Result<String> {
    let s = input.trim().trim_matches(['"', '\'', '<', '>']);
    let lower = s.to_ascii_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        s.to_string()
    } else if s.contains("://") {
        return Err(format!("Hanya link http/https yang didukung: {s}"));
    } else {
        format!("https://{s}")
    };
    let h = host(&url);
    let valid = h.contains('.') || h == "localhost";
    if !valid || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("Bukan link yang valid: {input}"));
    }
    Ok(url)
}

/// Nama host huruf kecil, tanpa userinfo dan port.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("").to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(args: &[&str]) -> Result<Options> {
        match parse(args.iter().map(OsString::from))? {
            Action::Download(o) => Ok(o),
            other => panic!("bukan unduhan: {other:?}"),
        }
    }

    #[test]
    fn parses_options_and_passthrough() {
        let o = opts(&["-q", "720p", "--out=x", "youtu.be/a", "-a", "--", "--write-subs"]).unwrap();
        assert_eq!(o.urls, ["https://youtu.be/a"]);
        assert_eq!((o.max_res, o.audio), (Some(720), true));
        assert_eq!(o.out, PathBuf::from("x"));
        assert_eq!(o.extra, ["--write-subs"]);
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            &["--nope"][..],
            &["-q"],
            &["-q", "abc"],
            &["-q", "0"],
            &["--audio=1"],
            &["file:///etc/passwd"],
            &["halo"],
        ] {
            assert!(opts(bad).is_err(), "{bad:?} seharusnya ditolak");
        }
    }

    #[test]
    fn keeps_equals_sign_in_urls() {
        let url = "https://www.youtube.com/watch?v=abc&list=x";
        assert_eq!(opts(&[url]).unwrap().urls, [url]);
    }

    #[test]
    fn reads_link_list() {
        let list = "\u{feff}# komentar\r\nhttps://a.com/1\r\n\r\n  b.com/2 \n";
        assert_eq!(parse_list(list).unwrap(), ["https://a.com/1", "https://b.com/2"]);
    }

    #[test]
    fn extracts_host() {
        assert_eq!(host("https://VT.TikTok.com:443/x"), "vt.tiktok.com");
        assert_eq!(host("https://tiktok.com@evil.com/x"), "evil.com");
    }
}
