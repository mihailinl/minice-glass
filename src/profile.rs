//! A sampling profile of the whole process for measuring frames (feature `profile`, not in a normal build: no perf
//! here, perf_event_paranoid is 2). An app calls `from_env("MINICE_FILES_PPROF")` at start; then `VAR=OUT` starts
//! sampling `VAR_WAIT` seconds after start (default 8), samples for `VAR_SECS` (default 6) at 1 kHz (SIGPROF), and
//! writes folded stacks to OUT ("root;...;leaf count" per line, the input of flamegraph tools and
//! tools/fold-top.py). Build the app with `--profile profiling` (symbols) for names.
use std::io::Write;
use std::time::Duration;

pub fn from_env(var: &str) {
    let Some(out) = std::env::var_os(var) else { return };
    let secs = |k: &str, d: u64| std::env::var(format!("{var}_{k}")).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (wait, run) = (secs("WAIT", 8), secs("SECS", 6));
    let var = var.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(wait));
        let guard = match pprof::ProfilerGuardBuilder::default().frequency(1000).blocklist(&["libc", "libgcc", "pthread", "vdso"]).build() {
            Ok(g) => g,
            Err(e) => return eprintln!("{var}: profile: {e}"),
        };
        std::thread::sleep(Duration::from_secs(run));
        let report = match guard.report().build() {
            Ok(r) => r,
            Err(e) => return eprintln!("{var}: profile: {e}"),
        };
        let mut f = match std::fs::File::create(&out) {
            Ok(f) => std::io::BufWriter::new(f),
            Err(e) => return eprintln!("{var}: profile: {e}"),
        };
        for (frames, count) in report.data.iter() {
            // frames.frames runs from the leaf to the root; each frame may hold inlined symbols, innermost first
            let names: Vec<String> = frames.frames.iter().rev().flat_map(|f| f.iter().rev().map(|s| s.name())).collect();
            let _ = writeln!(f, "{};{} {count}", frames.thread_name, names.join(";"));
        }
        let _ = f.flush();
        eprintln!("{var}: profile written ({run} s)");
    });
}
