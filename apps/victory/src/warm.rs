//! `victory warm`: host pipelines made ahead of a run (`known_pipelines`), in
//! processes of their own: a compiler that crashes or hangs costs one pipeline.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use victory_hle::known_pipelines as known;

/// Pipelines a process makes before another takes its place: the compiler's
/// and the translations' memory goes with it.
const AT_ONCE: usize = 40;
/// A pipeline that takes longer is taken for one the compiler hangs on.
const LONGEST: Duration = Duration::from_secs(180);

/// A progress line after every so many pipelines (read by the launcher:
/// "<made> of <all>, <seconds> s, ...").
const PROGRESS_EVERY: usize = 250;

/// As the runs count one that takes long.
const SLOW_MS: f64 = 1000.0;

fn folder() -> Result<PathBuf> {
    let cfg = victory_core::Config::load()?;
    Ok(cfg.cache_subdir("shaders")?.with_file_name("pipelines"))
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    jobs: Option<usize>,
    limit: Option<usize>,
    again: bool,
    used: bool,
    these: Option<String>,
    waited: bool,
    seconds: Option<u64>,
) -> Result<()> {
    let dir = folder()?;
    if let Some(these) = these {
        return make(&dir, &these);
    }
    let began = Instant::now();
    victory_hle::known_pipelines::use_translations(dir.with_file_name("shaders"));
    let fingerprint = known::fingerprint();
    let done_file = dir.join("warm-done.txt");
    let bad_file = dir.join("warm-bad.txt");
    let keys = known::keys(&dir);
    let listed = std::fs::read_to_string(&done_file).unwrap_or_default();
    let mut done: HashSet<&str> = HashSet::new();
    for line in listed.lines() {
        if let Some((of, key)) = line.split_once(' ')
            && of == fingerprint
        {
            done.insert(key);
        }
    }
    let bad = std::fs::read_to_string(&bad_file).unwrap_or_default();
    let bad: HashSet<&str> = bad.lines().filter_map(|l| l.split(' ').next()).collect();
    let early = std::fs::read_to_string(dir.join("early-pipelines.txt")).unwrap_or_default();
    let early: HashSet<&str> = early.lines().collect();
    // `--waited` (ported from VIctory-NVIDIA 14490dab): compute pipelines and
    // passes over the screen, which a run waits for, and no earlier run drew
    // with (those are `--used`'s).
    // `VICTORY_WARM_WAITED_FIRST=1` (off by default): after those earlier
    // runs drew with, the pipelines a run waits for when one is first asked
    // for (`--waited`'s: compute pipelines and passes over the screen), then
    // the rest. A run whose early list is short (a first run, or one that
    // ended without its last saves: 23 of some 2,000 drawn with, 2026-12-02)
    // otherwise finds the ones it needs spread over the whole warm-up, and a
    // Skip after a few minutes leaves nearly all of them to be compiled in
    // the run, behind a black picture.
    let waited_first = std::env::var_os("VICTORY_WARM_WAITED_FIRST").is_some_and(|v| v == "1");
    let waiting = if waited || waited_first { known::waited(&dir) } else { HashSet::new() };
    // Those earlier runs drew with first, the others in no order (by key).
    let mut all: Vec<usize> = (0..keys.len())
        .filter(|&n| {
            let key = keys[n].as_str();
            (again || !done.contains(key))
                && !bad.contains(key)
                && (!used || early.contains(key))
                && (!waited || (waiting.contains(key) && !early.contains(key)))
        })
        .collect();
    all.sort_by_key(|&n| {
        let key = keys[n].as_str();
        (!early.contains(key), waited_first && !waiting.contains(key), key)
    });
    if waited_first {
        let ahead = all.iter().filter(|&&n| early.contains(keys[n].as_str()) || waiting.contains(keys[n].as_str())).count();
        println!("VICTORY_WARM_WAITED_FIRST: {ahead} drawn with before or waited for go first");
    }
    if waited {
        println!("--waited: {} compute pipelines and passes over the screen known, {} of them left to make", waiting.len(), all.len());
    }
    all.truncate(limit.unwrap_or(usize::MAX));
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let jobs = jobs.unwrap_or(cores * 2 / 3).max(1);
    println!(
        "{} pipelines known, {} made before ({fingerprint}), {} bad; {} to make, {jobs} processes",
        keys.len(),
        done.len(),
        bad.len(),
        all.len()
    );
    let chunks: Vec<&[usize]> = all.chunks(AT_ONCE).collect();
    let deadline = seconds.map(Duration::from_secs);
    let next = AtomicUsize::new(0);
    let state = Mutex::new((Vec::<f64>::new(), 0usize, 0usize));
    let done_out = Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&done_file)?);
    // (Read back by the runs: these are made beside the others, not before.)
    let slow_out = Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(dir.join("slow-pipelines.txt"))?);
    let bad_out = Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&bad_file)?);
    // The pipelines that get no host pipeline (a shader that does not
    // translate, or the driver refused it), named with their shaders: the
    // count alone ("22 have no host pipeline") did not say which, nor whether
    // a run draws with them (docs/dropped-draws.md). Written to
    // `warm-refused.txt` at the end: key, then `stage:hash` joined by `+`.
    let refused_out = Mutex::new(Vec::<String>::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.min(chunks.len()) {
            s.spawn(|| {
                // (`--seconds`: no new chunk past the time; the one in hand is finished.)
                while let Some(&chunk) = chunks.get(next.fetch_add(1, Ordering::Relaxed))
                    && deadline.is_none_or(|d| began.elapsed() < d)
                {
                    let mut rest = chunk;
                    while !rest.is_empty() {
                        let (made, ended) = child(rest, |n, ms, there, shaders| {
                            if ms >= SLOW_MS {
                                let _ = writeln!(lock(&slow_out), "\n{} {ms:.0}", keys[n]);
                            }
                            if !there {
                                lock(&refused_out).push(format!("{} {shaders}", keys[n]));
                            }
                            let mut state = lock(&state);
                            state.0.push(ms);
                            state.1 += usize::from(!there);
                            let count = state.0.len();
                            // Every 250 (1,000 before): a cold driver makes some 40 a
                            // second here, and the launcher's bar moved every 25 s.
                            if count.is_multiple_of(PROGRESS_EVERY) {
                                let spent = began.elapsed().as_secs_f64();
                                println!("{count} of {}, {spent:.0} s, {:.0} a second", all.len(), count as f64 / spent.max(0.001));
                            }
                            drop(state);
                            let _ = writeln!(lock(&done_out), "{fingerprint} {}", keys[n]);
                        });
                        rest = &rest[made.min(rest.len())..];
                        match (ended, rest.split_first()) {
                            (Some(why), Some((&n, after))) => {
                                // The one it was at.
                                println!("pipeline {n} {}: {why}", keys[n]);
                                let _ = writeln!(lock(&bad_out), "{} {why}", keys[n]);
                                lock(&state).2 += 1;
                                rest = after;
                            }
                            _ => break,
                        }
                    }
                }
            });
        }
    });
    let (mut times, refused, crashed) = state.into_inner().unwrap_or_else(|e| e.into_inner());
    times.sort_by(f64::total_cmp);
    let at = |q: f64| times.get((times.len() as f64 * q) as usize).copied().unwrap_or(0.0);
    println!(
        "{} made in {:.0} s ({refused} have no host pipeline, {crashed} ended their process); ms each: median {:.1}, p90 {:.1}, p99 {:.1}, most {:.0}, sum {:.0} s",
        times.len(),
        began.elapsed().as_secs_f64(),
        at(0.5),
        at(0.9),
        at(0.99),
        times.last().copied().unwrap_or(0.0),
        times.iter().sum::<f64>() / 1e3
    );
    let mut refused_list = refused_out.into_inner().unwrap_or_else(|e| e.into_inner());
    if !refused_list.is_empty() {
        refused_list.sort();
        // Its shaders, not the key, so that a run's drop lines and the
        // translator's refusals can be matched to them.
        let shown: Vec<&str> = refused_list.iter().filter_map(|l| l.split_once(' ').map(|(_, s)| s)).collect();
        println!("without a host pipeline: {}", shown.join(", "));
        let text: String = refused_list.iter().map(|l| format!("{fingerprint} {l}\n")).collect();
        let _ = std::fs::write(dir.join("warm-refused.txt"), text);
    }
    if let Some(d) = deadline
        && times.len() + crashed < all.len()
    {
        println!("--seconds {}: {} left for a later warm-up", d.as_secs(), all.len() - times.len() - crashed);
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Has a process make `these`; how many it made, and how it ended if not well.
/// `each` is told a pipeline's number, milliseconds, whether it has a host
/// pipeline, and if not its shaders (`stage:hash`, joined by `+`).
fn child(these: &[usize], mut each: impl FnMut(usize, f64, bool, &str)) -> (usize, Option<String>) {
    let list: Vec<String> = these.iter().map(usize::to_string).collect();
    let spawned = std::env::current_exe().and_then(|exe| {
        use std::os::windows::process::CommandExt;
        const IDLE_PRIORITY_CLASS: u32 = 0x40;
        Command::new(exe)
            .args(["warm", "--these", &list.join(",")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(IDLE_PRIORITY_CLASS)
            .spawn()
    });
    let Ok(mut process) = spawned else { return (these.len(), None) };
    let Some(out) = process.stdout.take() else { return (these.len(), None) };
    let process = Mutex::new(process);
    let (heard, over) = (Mutex::new(Instant::now()), AtomicBool::new(false));
    let hung = AtomicBool::new(false);
    let mut made = 0;
    std::thread::scope(|s| {
        let watchdog = s.spawn(|| {
            loop {
                std::thread::park_timeout(Duration::from_millis(500));
                if over.load(Ordering::Acquire) {
                    return;
                }
                if lock(&heard).elapsed() > LONGEST {
                    hung.store(true, Ordering::Relaxed);
                    let _ = lock(&process).kill();
                    return;
                }
            }
        });
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            *lock(&heard) = Instant::now();
            let mut words = line.split(' ');
            if words.next() == Some("made")
                && let (Some(n), Some(ms), Some(there)) = (words.next(), words.next(), words.next())
                && let (Ok(n), Ok(ms)) = (n.parse(), ms.parse())
            {
                made += 1;
                each(n, ms, there == "1", words.next().unwrap_or(""));
            }
        }
        over.store(true, Ordering::Release);
        watchdog.thread().unpark();
    });
    let status = lock(&process).wait();
    let well = status.as_ref().is_ok_and(|s| s.success());
    if well {
        return (these.len(), None);
    }
    let why = if hung.load(Ordering::Relaxed) {
        format!("hung for {} s", LONGEST.as_secs())
    } else {
        status.map_or_else(|e| e.to_string(), |s| format!("{s}"))
    };
    (made, Some(why))
}

/// What such a process does.
fn make(dir: &Path, these: &str) -> Result<()> {
    let these: Vec<usize> = these.split(',').map(|n| n.parse().context("--these")).collect::<Result<_>>()?;
    let cfg = victory_core::Config::load()?;
    victory_hle::known_pipelines::use_translations(cfg.cache_subdir("shaders")?);
    let mut out = std::io::stdout();
    known::make(dir, &these, |n, came| {
        let told = match came {
            None => writeln!(out, "at {n}"),
            Some((ms, there, shaders)) => writeln!(out, "made {n} {ms:.2} {} {shaders}", u8::from(there)),
        };
        if told.and_then(|()| out.flush()).is_err() {
            // Whoever asked is gone.
            std::process::exit(1);
        }
    });
    // Without what a run's end does (nothing to save, the host's threads).
    let _ = out.flush();
    std::process::exit(0)
}
