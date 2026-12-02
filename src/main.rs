mod demo;
mod doctor;
mod fmt;
mod import;
mod journal;
mod link;
mod model;
mod prune;
mod show;
mod store;
mod text;
mod tui;

use std::io::{IsTerminal, Write};

const HELP: &str = "\
synapse — see how coding agents hand work to each other

USAGE
  synapse [options]
  synapse show [--demo] [JOB|RUN|NAME|last]   print a job's thread as Markdown (default last)
  synapse doctor                             check the orch hook, record folder and linked logs
  synapse import [--dry-run]                 add past codex exec sessions as imported jobs
  synapse prune --older-than <N>d [--shots-only] [--dry-run]   delete old archive copies

OPTIONS
      --demo             use synthetic data only
      --here             only the project in the current folder
      --follow           open the thread of every new job as it starts
      --no-mouse         keep the terminal's own mouse selection (no wheel scrolling)
      --once             print one frame as plain text and exit
      --screenshot <F>   save one frame as SVG and exit
      --size <WxH>       frame size for --once/--screenshot (default COLUMNS/LINES or 93x37)
      --view <VIEW>      jobs, thread or commits (default jobs)
      --job <ID|NAME>    job to select or open
      --theme <THEME>    SVG colours: light (default) or dark
      --json             print all jobs as JSON and exit
  -h, --help             show this help
  -V, --version          show version

RECORDS
  orch writes $AGENT_SYNAPSE_HOME/journal/*.jsonl and archive/ (default ~/.agent-synapse).
  synapse only reads them. AGENT_SYNAPSE=0 turns recording off in orch.

KEYS
  ↑/↓ j/k move · Space/b page · g/G ends · Enter open/expand · Esc back
  Tab jobs/commits · p project · a agent · s status · n/N key items · ? help · q quit
";

fn die(msg: &str) -> ! {
    eprintln!("synapse: {msg}");
    std::process::exit(2);
}

fn parse_size(size: &str) -> Option<(u16, u16)> {
    let (w, h) = size.split_once('x')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    ((1..=400).contains(&w) && (1..=200).contains(&h)).then_some((w, h))
}

fn env_size() -> (u16, u16) {
    let env = |k: &str| std::env::var(k).ok()?.parse::<u16>().ok();
    (
        env("COLUMNS").unwrap_or(93).clamp(1, 400),
        env("LINES").unwrap_or(37).clamp(1, 200),
    )
}

fn here() -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    Some(dir.file_name()?.to_string_lossy().into_owned())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> String {
    args.next()
        .filter(|v| !v.starts_with("--"))
        .unwrap_or_else(|| die(&format!("{flag} needs a value")))
}

fn main() {
    let mut opts = tui::Opts {
        demo: false,
        view: tui::View::Jobs,
        job: None,
        mouse: true,
        follow: false,
        here: None,
    };
    let mut once = false;
    let mut json = false;
    let mut screenshot = None;
    let mut size = None;
    let mut theme = tui::Theme::Light;
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| a == "doctor") {
        std::process::exit(doctor::run());
    }
    if args.peek().is_some_and(|a| a == "import") {
        args.next();
        let mut dry = false;
        for a in args {
            match a.as_str() {
                "--dry-run" => dry = true,
                _ => die(&format!("unexpected argument '{a}'")),
            }
        }
        std::process::exit(import::run(dry));
    }
    if args.peek().is_some_and(|a| a == "prune") {
        args.next();
        let (mut days, mut shots, mut dry) = (None, false, false);
        while let Some(a) = args.next() {
            match a.as_str() {
                "--older-than" => days = args.next().and_then(|v| prune::parse_days(&v)),
                "--shots-only" => shots = true,
                "--dry-run" => dry = true,
                _ => die(&format!("unexpected argument '{a}'")),
            }
        }
        let days = days.unwrap_or_else(|| die("prune needs --older-than <N>d"));
        std::process::exit(prune::run(days, shots, dry));
    }
    if args.peek().is_some_and(|a| a == "show") {
        args.next();
        let mut demo = false;
        let mut key = None;
        for a in args {
            match a.as_str() {
                "--demo" => demo = true,
                _ if key.is_none() && !a.starts_with("--") => key = Some(a),
                _ => die(&format!("unexpected argument '{a}'")),
            }
        }
        let key = key.unwrap_or_else(|| "last".into());
        let now = chrono::Local::now().timestamp();
        let data = store::Source::open(demo).snapshot(now);
        let job = show::pick(&data, &key).unwrap_or_else(|| {
            die(&format!(
                "no job '{key}' (records: {})",
                store::home().display()
            ))
        });
        print!("{}", show::markdown(job, now));
        return;
    }
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("synapse {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--demo" => opts.demo = true,
            "--here" => opts.here = here(),
            "--follow" => opts.follow = true,
            "--no-mouse" => opts.mouse = false,
            "--once" => once = true,
            "--json" => json = true,
            "--screenshot" => screenshot = Some(value(&mut args, "--screenshot")),
            "--size" => {
                size = Some(
                    parse_size(&value(&mut args, "--size"))
                        .unwrap_or_else(|| die("--size needs WxH between 1x1 and 400x200")),
                );
            }
            "--view" => {
                opts.view = match value(&mut args, "--view").as_str() {
                    "jobs" => tui::View::Jobs,
                    "thread" => tui::View::Thread,
                    "commits" => tui::View::Commits,
                    _ => die("--view must be jobs, thread or commits"),
                }
            }
            "--job" => opts.job = Some(value(&mut args, "--job")),
            "--theme" => {
                theme = match value(&mut args, "--theme").as_str() {
                    "light" => tui::Theme::Light,
                    "dark" => tui::Theme::Dark,
                    _ => die("--theme must be light or dark"),
                }
            }
            other => die(&format!("unknown option '{other}' (see --help)")),
        }
    }
    if size.is_some() && !once && screenshot.is_none() {
        die("--size needs --once or --screenshot");
    }
    let now = if opts.demo && (once || screenshot.is_some()) {
        demo::fixed_now()
    } else {
        chrono::Local::now().timestamp()
    };
    if json {
        let data = store::Source::open(opts.demo).snapshot(now);
        println!(
            "{}",
            serde_json::to_string_pretty(&show::json(&data, now)).unwrap_or_default()
        );
        return;
    }
    if once || screenshot.is_some() {
        let (w, h) = size.unwrap_or_else(env_size);
        if let Some(path) = screenshot {
            let svg = tui::svg(&opts, now, w, h, theme).unwrap_or_else(|e| die(&e));
            std::fs::write(&path, svg)
                .unwrap_or_else(|e| die(&format!("cannot write '{path}': {e}")));
            return;
        }
        let text = tui::once(&opts, now, w, h).unwrap_or_else(|e| die(&e));
        let _ = std::io::stdout().lock().write_all(text.as_bytes());
        return;
    }
    if !std::io::stdout().is_terminal() {
        die("the live view needs a terminal; use --once for scripts");
    }
    if let Err(e) = tui::run(opts) {
        die(&e.to_string());
    }
}
