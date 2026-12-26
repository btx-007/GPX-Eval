//! GPX Eval: statistics and maps for hikes, road rides and mountain bike rides.

mod analysis;
mod classify;
mod desktop;
mod geo;
mod gpx;
mod http;
mod i18n;
mod library;
mod output;
mod server;
mod store;
mod surface;
mod track;

use clap::Parser;
use classify::Activity;
use i18n::Lang;
use library::Library;
use output::Units;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use track::Smoothing;

/// Evaluates GPX tracks of hikes, road rides and mountain bike rides.
///
/// Without an output option the app window opens. Without any files the
/// program looks for GPX files in the current folder and below.
#[derive(Parser)]
#[command(version, max_term_width = 100)]
struct Args {
    /// GPX files or folders
    paths: Vec<PathBuf>,

    /// Print a report to the terminal instead of opening the app
    #[arg(short, long, help_heading = "Output")]
    text: bool,
    /// Write a page with map and charts that opens in any browser
    #[arg(long, value_name = "FILE", help_heading = "Output")]
    html: Option<PathBuf>,
    /// Write one line per activity; "-" for the terminal
    #[arg(long, value_name = "FILE", help_heading = "Output")]
    csv: Option<PathBuf>,
    /// Write every number the program computes; "-" for the terminal
    #[arg(long, value_name = "FILE", help_heading = "Output")]
    json: Option<PathBuf>,

    /// Set the activity instead of detecting it
    #[arg(short, long, value_enum, help_heading = "Analysis")]
    activity: Option<Activity>,
    /// Units for everything shown (default: metric, or as saved in the settings)
    #[arg(short, long, value_enum, help_heading = "Analysis")]
    units: Option<Units>,
    /// Language (default: that of the system, or as saved in the settings)
    #[arg(short, long, value_enum, help_heading = "Analysis")]
    lang: Option<Lang>,
    /// Your weight, for energy and power, such as 75, 75kg or 165lb
    #[arg(long, value_name = "WEIGHT", value_parser = weight, help_heading = "Analysis")]
    weight: Option<f64>,
    /// Weight of the bike
    #[arg(long, value_name = "WEIGHT", value_parser = weight, help_heading = "Analysis")]
    bike_weight: Option<f64>,
    /// Weight of the backpack, for hikes
    #[arg(long, value_name = "WEIGHT", value_parser = weight, help_heading = "Analysis")]
    pack_weight: Option<f64>,
    /// Your maximum heart rate, for the zones
    #[arg(long, value_name = "BPM", help_heading = "Analysis")]
    max_hr: Option<f64>,
    /// Elevation smoothing: "low" for barometers, "high" for noisy GPS
    #[arg(long, value_enum, help_heading = "Analysis")]
    smoothing: Option<Smoothing>,
    /// Smallest height change that counts as ascent
    #[arg(long, value_name = "METRES", help_heading = "Analysis")]
    ele_threshold: Option<f64>,

    /// Use the default browser instead of an app window
    #[arg(long, help_heading = "App")]
    browser: bool,
    /// Start without opening anything and keep running
    #[arg(long, help_heading = "App")]
    serve: bool,
    /// Port of the app (default: 47620, or any free one if that is taken)
    #[arg(long, help_heading = "App")]
    port: Option<u16>,
}

/// Reads a weight in kg, or in pounds if it ends in "lb" or "lbs".
fn weight(text: &str) -> Result<f64, String> {
    let t = text.trim().to_lowercase();
    let (number, factor) = match t.strip_suffix("lbs").or(t.strip_suffix("lb")) {
        Some(n) => (n, 0.453_592_37),
        None => (t.strip_suffix("kg").unwrap_or(&t), 1.0),
    };
    match number.trim().replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(v * factor),
        _ => Err("use a number such as 75, 75kg or 165lb".into()),
    }
}

fn write_out(path: &Path, text: &str) -> Result<(), String> {
    if path == Path::new("-") {
        // Ignore a closed pipe, as in `gpx-eval --csv - | head`.
        let _ = std::io::stdout().write_all(text.as_bytes());
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    eprintln!("Wrote {}", path.display());
    Ok(())
}

fn spawn(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> bool {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

/// Opens the app: a plain window from Edge or Chrome if there is one,
/// otherwise a tab in the default browser.
fn open_window(url: &str, tab: bool, windowed: bool, lang: Lang) {
    let app = format!("--app={url}");
    let app = [app.as_str(), "--window-size=1500,950"];
    let opened = if cfg!(windows) {
        let known = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).flat_map(|d| {
            ["Microsoft\\Edge\\Application\\msedge.exe", "Google\\Chrome\\Application\\chrome.exe"]
                .map(|p| PathBuf::from(&d).join(p))
        });
        let mut known = known.filter(|p| p.exists());
        (!tab && known.next().is_some_and(|p| spawn(p, &app))) || spawn("rundll32", &["url.dll,FileProtocolHandler", url])
    } else if cfg!(target_os = "macos") {
        spawn("open", &[url])
    } else {
        (!tab && ["google-chrome", "chromium", "microsoft-edge"].iter().any(|b| spawn(b, &app))) || spawn("xdg-open", &[url])
    };
    if !opened && windowed {
        desktop::message(&lang.t("No browser could be started. Please open this address in one: {0}", &[url]));
    } else if !opened {
        println!("Please open the address above in your browser.");
    }
}

fn run(windowed: bool) -> Result<(), String> {
    let args = Args::parse();
    let mut settings = store::load();
    let o = &mut settings.options;
    o.activity = args.activity;
    o.weight = args.weight.unwrap_or(o.weight);
    o.bike_weight = args.bike_weight.unwrap_or(o.bike_weight);
    o.pack_weight = args.pack_weight.unwrap_or(o.pack_weight);
    o.max_hr = args.max_hr.or(o.max_hr);
    o.smoothing = args.smoothing.unwrap_or(o.smoothing);
    o.ele_threshold = args.ele_threshold.or(o.ele_threshold);
    settings.units = args.units.unwrap_or(settings.units);
    let units = settings.units;
    settings.lang = args.lang.or(settings.lang);
    let lang = settings.lang();

    let batch = args.text || args.html.is_some() || args.csv.is_some() || args.json.is_some();
    let paths = if args.paths.is_empty() { vec![PathBuf::from(".")] } else { args.paths.clone() };
    let files = library::collect(&paths, if args.paths.is_empty() { 3 } else { 10 });

    let mut library = Library::default();
    let mut skipped: Vec<String> = Vec::new();
    for f in &files {
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().to_string());
        let res = std::fs::read(f).map_err(|e| e.to_string()).and_then(|d| library.add(&name, &d, &settings));
        if let Err(e) = res {
            skipped.push(format!("{name}: {e}"));
            eprintln!("Skipped {}: {e}", f.display());
        }
    }
    if !batch {
        let changed = args.activity.is_some() || args.weight.is_some() || args.bike_weight.is_some()
            || args.pack_weight.is_some() || args.max_hr.is_some() || args.smoothing.is_some()
            || args.ele_threshold.is_some() || args.units.is_some() || args.lang.is_some();
        let state = server::State { library, settings, persist: !changed, skipped };
        let (serve, tab) = (args.serve, args.browser);
        return server::run(state, args.port, serve, |url| {
            if !serve {
                open_window(url, tab, windowed, lang);
            }
        });
    }

    if library.entries.is_empty() {
        return Err("found no usable GPX file".into());
    }
    let list: Vec<_> = library.entries.into_iter().map(|e| e.analysis).collect();
    if args.text {
        let text: String = list.iter().map(|a| output::text(a, units, lang)).collect();
        let _ = std::io::stdout().write_all(text.as_bytes());
    }
    if let Some(p) = &args.html {
        write_out(p, &output::html(&list, units, lang)?)?;
    }
    if let Some(p) = &args.csv {
        write_out(p, &output::csv(&list))?;
    }
    if let Some(p) = &args.json {
        write_out(p, &serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?)?;
    }
    if skipped.is_empty() { Ok(()) } else { Err(format!("{} file(s) could not be read", skipped.len())) }
}

/// Runs the program. `windowed` means that there is no terminal to print to,
/// so problems are shown in a message box.
pub fn start(windowed: bool) -> ExitCode {
    // With an option such as --text or --help somebody is at a terminal.
    let windowed = windowed && !(std::env::args_os().skip(1).any(|a| a.to_string_lossy().starts_with('-')) && desktop::use_terminal());
    match run(windowed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if windowed => {
            desktop::message(&e);
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights() {
        assert_eq!(weight("75"), Ok(75.0));
        assert_eq!(weight("75,5 kg"), Ok(75.5));
        assert!((weight("165 lbs").unwrap() - 74.84).abs() < 0.01);
        assert!(weight("heavy").is_err() && weight("-3").is_err());
    }
}
