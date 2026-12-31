mod cli;
mod direct;
mod download;
mod engine;
mod sha256;
mod term;

use cli::{Action, Options};
use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

type Result<T> = std::result::Result<T, String>;

fn main() -> ExitCode {
    term::init();
    let action = match cli::parse(std::env::args_os().skip(1)) {
        Ok(action) => action,
        Err(e) => {
            term::error(&e);
            eprintln!("  Lihat bantuan: yoink --help");
            return ExitCode::from(2);
        }
    };
    let result = match action {
        Action::Help => {
            print!("{}", cli::HELP);
            Ok(())
        }
        Action::Version => {
            println!("yoink {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Action::Update => engine::install().map(|_| ()),
        Action::Doctor => {
            engine::doctor();
            Ok(())
        }
        Action::Download(options) if options.urls.is_empty() => interactive(options),
        Action::Download(options) => run_all(&options),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            term::error(&e);
            ExitCode::FAILURE
        }
    }
}

fn run_all(options: &Options) -> Result<()> {
    std::fs::create_dir_all(&options.out)
        .map_err(|e| format!("Folder {} tidak bisa dibuat: {e}", options.out.display()))?;
    let total = options.urls.len();
    let mut failed = Vec::new();
    for (i, url) in options.urls.iter().enumerate() {
        if total > 1 {
            println!("{}", term::dim(&format!("[{}/{total}] {url}", i + 1)));
        }
        let result = if options.force_file || direct::is_file_url(url) {
            direct::fetch(url, &options.out)
        } else {
            download::run(url, options)
        };
        if let Err(e) = result {
            term::error(&e);
            failed.push(url.as_str());
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    if total == 1 {
        return Err("Unduhan gagal.".into());
    }
    Err(format!(
        "{} dari {total} link gagal:\n  {}",
        failed.len(),
        failed.join("\n  ")
    ))
}

/// Mode tanpa argumen: tempel link, pilih kualitas, ulangi.
fn interactive(mut options: Options) -> Result<()> {
    if !io::stdin().is_terminal() {
        return Err("Tidak ada link. Contoh: yoink https://www.tiktok.com/@user/video/123".into());
    }
    println!("{}", term::bold("Yoink - pengunduh video"));
    println!("Simpan ke: {}", options.out.display());
    println!("{}", term::dim("Tempel link lalu Enter. Kosongkan untuk keluar.\n"));
    loop {
        let Some(line) = ask("Link     > ")? else { return Ok(()) };
        if line.is_empty() {
            return Ok(());
        }
        let urls: Result<Vec<_>> = line.split_whitespace().map(cli::normalize_url).collect();
        options.urls = match urls {
            Ok(urls) => urls,
            Err(e) => {
                term::error(&e);
                continue;
            }
        };
        if !options.urls.iter().all(|u| options.force_file || direct::is_file_url(u)) {
            println!("  1) Video terbaik  2) Video 1080p  3) Video 720p  4) Video 480p  5) Audio saja (MP3)");
            println!("  6) Resolusi tertinggi (mungkin butuh codec tambahan)");
            println!("{}", term::dim("  Atau ketik resolusi lain, misalnya 1440 atau 360."));
            let Some(answer) = ask("Pilihan [1] > ")? else { return Ok(()) };
            match parse_choice(&answer) {
                Some(choice) => (options.audio, options.max_res, options.best) = choice,
                None => {
                    term::error("Pilih 1 sampai 6, atau ketik resolusi minimal 144.");
                    continue;
                }
            }
        }
        if let Err(e) = run_all(&options) {
            term::error(&e);
        }
        println!();
    }
}

/// Pilihan menu menjadi (audio saja, batas resolusi, resolusi tertinggi).
fn parse_choice(answer: &str) -> Option<(bool, Option<u32>, bool)> {
    Some(match answer {
        "" | "1" => (false, None, false),
        "2" => (false, Some(1080), false),
        "3" => (false, Some(720), false),
        "4" => (false, Some(480), false),
        "5" => (true, None, false),
        "6" => (false, None, true),
        other => {
            let res = other.trim_end_matches(['p', 'P']).parse().ok()?;
            if res < 144 {
                return None;
            }
            (false, Some(res), false)
        }
    })
}

fn ask(prompt: &str) -> Result<Option<String>> {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    match io::stdin().lock().read_line(&mut line) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(line.trim().to_string())),
        Err(e) => Err(format!("Input tidak terbaca: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_choice;

    #[test]
    fn menu_accepts_numbers_and_resolutions() {
        assert_eq!(parse_choice(""), Some((false, None, false)));
        assert_eq!(parse_choice("3"), Some((false, Some(720), false)));
        assert_eq!(parse_choice("5"), Some((true, None, false)));
        assert_eq!(parse_choice("6"), Some((false, None, true)));
        assert_eq!(parse_choice("1440p"), Some((false, Some(1440), false)));
        assert_eq!(parse_choice("9"), None);
        assert_eq!(parse_choice("abc"), None);
    }
}
