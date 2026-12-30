use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DEFAULT_SIZES: [u64; 5] = [2500, 5000, 10000, 20000, 30000];
const LEAN_MODULES: [&str; 8] = [
    "Frame",
    "R1Rules",
    "R2Facts",
    "R3Codec",
    "R4Replay",
    "R7Header",
    "Observers",
    "R8Trace",
];
const CHECKER_MODULES: [&str; 2] = ["R7Header", "R8Trace"];

struct Config {
    bin: PathBuf,
    sizes: Vec<u64>,
    runs: u32,
    json: bool,
    json_out: Option<PathBuf>,
    markdown_out: Option<PathBuf>,
    lean: bool,
}

struct Sample {
    ms: u64,
    rss_kb: Option<u64>,
}

struct Metric {
    name: &'static str,
    ms: u64,
    rss_kb: Option<u64>,
}

struct SizeRow {
    size: u64,
    ops: u64,
    metrics: Vec<Metric>,
}

struct LeanRow {
    name: String,
    seconds: f64,
}

struct Meta {
    commit: String,
    flygraph_version: String,
    os: String,
    arch: String,
    cpu: String,
    ram: String,
    rustc: String,
    lean: String,
    command: String,
}

struct Report {
    meta: Meta,
    rows: Vec<SizeRow>,
    lean_rows: Vec<LeanRow>,
}

fn main() {
    if let Err(err) = run() {
        let _ = writeln!(io::stderr(), "{err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse_args()?;
    ensure_bin(&config.bin)?;
    let mut rows = Vec::new();
    for size in &config.sizes {
        rows.push(measure_size(&config, *size)?);
    }
    let lean_rows = if config.lean {
        measure_lean()?
    } else {
        Vec::new()
    };
    let report = Report {
        meta: collect_meta(&config.bin),
        rows,
        lean_rows,
    };
    emit_report(&config, &report)
}

fn parse_args() -> Result<Config, String> {
    let mut config = Config {
        bin: default_bin(),
        sizes: DEFAULT_SIZES.to_vec(),
        runs: 1,
        json: false,
        json_out: None,
        markdown_out: None,
        lean: false,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        apply_arg(&mut config, &arg, &mut args)?;
    }
    if config.runs == 0 {
        return Err(String::from("runs must be 1 or more"));
    }
    if config.sizes.is_empty() {
        return Err(String::from("sizes must not be empty"));
    }
    config.bin = resolve_bin(config.bin);
    config.json_out = config.json_out.map(resolve_out);
    config.markdown_out = config.markdown_out.map(resolve_out);
    Ok(config)
}

fn apply_arg(
    config: &mut Config,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    if arg == "--bench" || arg == "--" {
        return Ok(());
    }
    if arg == "--json" {
        config.json = true;
        return Ok(());
    }
    if arg == "--lean" {
        config.lean = true;
        return Ok(());
    }
    if arg == "--help" || arg == "-h" {
        print_help();
        std::process::exit(0);
    }
    apply_valued_arg(config, arg, args)
}

fn apply_valued_arg(
    config: &mut Config,
    arg: &str,
    args: &mut impl Iterator<Item = String>,
) -> Result<(), String> {
    if let Some(value) = flag_value(arg, "--bin") {
        config.bin = PathBuf::from(need_value(value, args, "--bin")?);
        return Ok(());
    }
    if let Some(value) = flag_value(arg, "--sizes") {
        config.sizes = parse_sizes(&need_value(value, args, "--sizes")?)?;
        return Ok(());
    }
    if let Some(value) = flag_value(arg, "--runs") {
        config.runs = parse_runs(&need_value(value, args, "--runs")?)?;
        return Ok(());
    }
    if let Some(value) = flag_value(arg, "--json-out") {
        config.json_out = Some(PathBuf::from(need_value(value, args, "--json-out")?));
        return Ok(());
    }
    if let Some(value) = flag_value(arg, "--markdown-out") {
        config.markdown_out = Some(PathBuf::from(need_value(value, args, "--markdown-out")?));
        return Ok(());
    }
    Err(format!("unknown argument {arg}"))
}

fn flag_value(arg: &str, flag: &str) -> Option<String> {
    if arg == flag {
        return Some(String::new());
    }
    let prefix = format!("{flag}=");
    arg.strip_prefix(&prefix).map(str::to_string)
}

fn need_value(
    value: String,
    args: &mut impl Iterator<Item = String>,
    flag: &str,
) -> Result<String, String> {
    if !value.is_empty() {
        return Ok(value);
    }
    match args.next() {
        Some(next) => Ok(next),
        None => Err(format!("{flag} needs a value")),
    }
}

fn parse_sizes(text: &str) -> Result<Vec<u64>, String> {
    let mut sizes = Vec::new();
    for part in text.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let size = trimmed
            .parse::<u64>()
            .map_err(|_| format!("invalid size {trimmed}"))?;
        if size < 4 {
            return Err(String::from("each size must be 4 or more"));
        }
        sizes.push(size);
    }
    Ok(sizes)
}

fn parse_runs(text: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .map_err(|_| format!("invalid runs {text}"))
}

fn print_help() {
    let text =
        "scaling --bin PATH --sizes N,N --runs N --json --json-out PATH --markdown-out PATH --lean";
    let _ = writeln!(io::stdout(), "{text}");
}

fn default_bin() -> PathBuf {
    if let Ok(path) = env::var("CARGO_BIN_EXE_flygraph") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return candidate;
        }
    }
    repo_root().join("target").join("release").join(bin_name())
}

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "flygraph.exe"
    } else {
        "flygraph"
    }
}

fn repo_root() -> PathBuf {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root.pop();
    root
}

fn resolve_bin(path: PathBuf) -> PathBuf {
    if path.is_file() {
        return path;
    }
    if path.is_relative() {
        let from_repo = repo_root().join(&path);
        if from_repo.is_file() {
            return from_repo;
        }
    }
    path
}

fn resolve_out(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        repo_root().join(path)
    }
}

fn ensure_bin(bin: &Path) -> Result<(), String> {
    if bin.is_file() {
        Ok(())
    } else {
        Err(format!("missing flygraph binary {}", bin.display()))
    }
}

fn measure_size(config: &Config, size: u64) -> Result<SizeRow, String> {
    let mut buckets: Vec<Vec<Sample>> = metric_names().iter().map(|_| Vec::new()).collect();
    for _ in 0..config.runs {
        let samples = measure_once(&config.bin, size)?;
        for (bucket, sample) in buckets.iter_mut().zip(samples) {
            bucket.push(sample);
        }
    }
    let mut metrics = Vec::new();
    for (name, bucket) in metric_names().iter().zip(buckets) {
        metrics.push(Metric {
            name,
            ms: median_ms(&bucket),
            rss_kb: max_rss(&bucket),
        });
    }
    Ok(SizeRow {
        size,
        ops: batch_op_count(size),
        metrics,
    })
}

fn metric_names() -> [&'static str; 6] {
    [
        "batch",
        "batch_replay",
        "node_get",
        "node_list",
        "node_ready",
        "node_set_kind",
    ]
}

fn batch_op_count(size: u64) -> u64 {
    let half = size / 2;
    half + half.saturating_sub(1)
}

fn measure_once(bin: &Path, size: u64) -> Result<Vec<Sample>, String> {
    let work = WorkDir::new()?;
    let store = work.path.join("store");
    seed_store(bin, &store)?;
    let ops = workload_ops(size, false);
    let ops_path = work.path.join("ops.ndjson");
    write_text(&ops_path, &ops)?;
    let batch = time_batch(bin, &store, &ops_path, false)?;
    let replay = time_replay(bin, &work.path, size)?;
    let get = time_cmd(bin, &store, None, &["node", "get", "5"])?;
    let list = time_cmd(
        bin,
        &store,
        None,
        &["node", "list", "--ids-only", "--limit", "5"],
    )?;
    let ready = time_cmd(
        bin,
        &store,
        None,
        &["node", "ready", "--depends-on", "depends", "--limit", "5"],
    )?;
    let write = time_cmd(
        bin,
        &store,
        Some("3000"),
        &["node", "set-kind", "5", "--kind", "task", "--value", "z"],
    )?;
    Ok(vec![batch, replay, get, list, ready, write])
}

fn seed_store(bin: &Path, store: &Path) -> Result<(), String> {
    run_ok(bin, store, Some("1000"), &["init"], None)?;
    run_ok(bin, store, Some("1000"), &["vocab", "add", "task"], None)?;
    run_ok(bin, store, Some("1000"), &["vocab", "add", "depends"], None)?;
    Ok(())
}

fn workload_ops(size: u64, replay: bool) -> String {
    let half = size / 2;
    let mut out = String::new();
    for i in 0..half {
        push_create_node(&mut out, i, replay);
    }
    for i in 1..half {
        push_create_edge(&mut out, i, replay);
    }
    out
}

fn push_create_node(out: &mut String, i: u64, replay: bool) {
    out.push_str("{\"op\":\"createNode\",\"key\":\"k");
    out.push_str(&i.to_string());
    out.push_str("\",\"kind\":\"task\",\"value\":\"v");
    out.push_str(&i.to_string());
    out.push('"');
    push_time(out, replay);
    out.push_str("}\n");
}

fn push_create_edge(out: &mut String, i: u64, replay: bool) {
    out.push_str("{\"op\":\"createEdge\",\"src\":");
    out.push_str(&(4 + i).to_string());
    out.push_str(",\"dst\":");
    out.push_str(&(3 + i).to_string());
    out.push_str(",\"kind\":\"depends\"");
    push_time(out, replay);
    out.push_str("}\n");
}

fn push_time(out: &mut String, replay: bool) {
    if replay {
        out.push_str(",\"time\":2000");
    }
}

fn time_batch(bin: &Path, store: &Path, ops: &Path, replay: bool) -> Result<Sample, String> {
    let args = if replay {
        vec!["batch", "--replay"]
    } else {
        vec!["batch"]
    };
    time_cmd_stdin(bin, store, Some("2000"), &args, ops)
}

fn time_replay(bin: &Path, work: &Path, size: u64) -> Result<Sample, String> {
    let store = work.join("replay");
    seed_store(bin, &store)?;
    let ops_path = work.join("replay.ndjson");
    write_text(&ops_path, &workload_ops(size, true))?;
    time_batch(bin, &store, &ops_path, true)
}

fn time_cmd(bin: &Path, store: &Path, now: Option<&str>, args: &[&str]) -> Result<Sample, String> {
    time_cmd_stdin_opt(bin, store, now, args, None)
}

fn time_cmd_stdin(
    bin: &Path,
    store: &Path,
    now: Option<&str>,
    args: &[&str],
    stdin_path: &Path,
) -> Result<Sample, String> {
    time_cmd_stdin_opt(bin, store, now, args, Some(stdin_path))
}

fn time_cmd_stdin_opt(
    bin: &Path,
    store: &Path,
    now: Option<&str>,
    args: &[&str],
    stdin_path: Option<&Path>,
) -> Result<Sample, String> {
    let mut command = flygraph_command(bin, store, now, args, stdin_path)?;
    let start = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|err| format!("spawn flygraph: {err}"))?;
    let pid = child.id();
    let mut peak = None;
    let spin_start = Instant::now();
    while peak.is_none() && spin_start.elapsed() < Duration::from_millis(50) {
        peak = read_rss_kb(pid);
    }
    let stderr = child.stderr.take();
    let stderr_thread = thread::spawn(move || read_stderr(stderr));
    let status = loop {
        peak = max_opt(peak, read_rss_kb(pid));
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(1)),
            Err(err) => return Err(format!("wait flygraph: {err}")),
        }
    };
    let ms = millis(start.elapsed());
    let stderr_text = join_stderr(stderr_thread);
    if status.success() {
        Ok(Sample { ms, rss_kb: peak })
    } else {
        Err(format!(
            "flygraph {} failed with {status}: {stderr_text}",
            args.join(" ")
        ))
    }
}

fn read_stderr(stderr: Option<std::process::ChildStderr>) -> String {
    let mut text = String::new();
    if let Some(mut handle) = stderr {
        let _ = handle.read_to_string(&mut text);
    }
    text
}

fn join_stderr(handle: thread::JoinHandle<String>) -> String {
    match handle.join() {
        Ok(text) => text,
        Err(_) => String::from("stderr thread panicked"),
    }
}

fn run_ok(
    bin: &Path,
    store: &Path,
    now: Option<&str>,
    args: &[&str],
    stdin_path: Option<&Path>,
) -> Result<(), String> {
    let mut command = flygraph_command(bin, store, now, args, stdin_path)?;
    let output = command
        .output()
        .map_err(|err| format!("run flygraph: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "flygraph {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn flygraph_command(
    bin: &Path,
    store: &Path,
    now: Option<&str>,
    args: &[&str],
    stdin_path: Option<&Path>,
) -> Result<Command, String> {
    let mut command = Command::new(bin);
    command.arg("--dir").arg(store);
    if let Some(now) = now {
        command.arg("--now").arg(now);
    }
    command.args(args);
    command.stdout(Stdio::null());
    command.stderr(Stdio::piped());
    match stdin_path {
        Some(path) => {
            let file = File::open(path).map_err(|err| format!("open {}: {err}", path.display()))?;
            command.stdin(Stdio::from(file));
        }
        None => {
            command.stdin(Stdio::null());
        }
    }
    Ok(command)
}

fn read_rss_kb(pid: u32) -> Option<u64> {
    let path = format!("/proc/{pid}/status");
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return parse_kb(rest);
        }
    }
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return parse_kb(rest);
        }
    }
    None
}

fn parse_kb(text: &str) -> Option<u64> {
    text.split_whitespace().next()?.parse().ok()
}

fn max_opt(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn median_ms(samples: &[Sample]) -> u64 {
    let mut values: Vec<u64> = samples.iter().map(|sample| sample.ms).collect();
    values.sort_unstable();
    median_u64(&values)
}

fn median_u64(values: &[u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2
    }
}

fn max_rss(samples: &[Sample]) -> Option<u64> {
    let mut peak = None;
    for sample in samples {
        peak = max_opt(peak, sample.rss_kb);
    }
    peak
}

fn measure_lean() -> Result<Vec<LeanRow>, String> {
    let lean = find_tool("lean")?;
    let checker = find_tool("leanchecker")?;
    let work = WorkDir::new()?;
    copy_lean_inputs(&work.path)?;
    let mut rows = Vec::new();
    for module in LEAN_MODULES {
        rows.push(time_lean_module(&lean, &work.path, module)?);
    }
    for module in CHECKER_MODULES {
        rows.push(time_leanchecker(&checker, &work.path, module)?);
    }
    rows.push(time_axiom_audit(&lean, &work.path)?);
    Ok(rows)
}

fn find_tool(name: &str) -> Result<PathBuf, String> {
    if let Ok(path) = env::var(name.to_uppercase()) {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    if let Some(found) = find_on_path(name) {
        return Ok(found);
    }
    let bundled = PathBuf::from("/tmp/lean-4.37.1-linux/bin").join(name);
    if bundled.is_file() {
        return Ok(bundled);
    }
    Err(format!("{name} is not installed"))
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn copy_lean_inputs(dest: &Path) -> Result<(), String> {
    let src = repo_root().join("spec").join("lean");
    for module in LEAN_MODULES {
        let name = format!("{module}.lean");
        copy_file(&src.join(&name), &dest.join(&name))?;
    }
    copy_file(
        &repo_root().join(".github").join("lean_axiom_audit.lean"),
        &dest.join("lean_axiom_audit.lean"),
    )
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|err| format!("copy {} -> {}: {err}", from.display(), to.display()))
}

fn time_lean_module(lean: &Path, dir: &Path, module: &str) -> Result<LeanRow, String> {
    let source = format!("{module}.lean");
    let olean = format!("{module}.olean");
    let start = Instant::now();
    run_lean(lean, dir, &["-o", &olean, &source])?;
    Ok(LeanRow {
        name: String::from(module),
        seconds: start.elapsed().as_secs_f64(),
    })
}

fn time_leanchecker(checker: &Path, dir: &Path, module: &str) -> Result<LeanRow, String> {
    let start = Instant::now();
    run_in_dir(checker, dir, &["--fresh", module], true)?;
    Ok(LeanRow {
        name: format!("leanchecker {module}"),
        seconds: start.elapsed().as_secs_f64(),
    })
}

fn time_axiom_audit(lean: &Path, dir: &Path) -> Result<LeanRow, String> {
    let start = Instant::now();
    run_lean(lean, dir, &["lean_axiom_audit.lean"])?;
    Ok(LeanRow {
        name: String::from("axiom_audit"),
        seconds: start.elapsed().as_secs_f64(),
    })
}

fn run_lean(lean: &Path, dir: &Path, args: &[&str]) -> Result<(), String> {
    run_in_dir(lean, dir, args, true)
}

fn run_in_dir(bin: &Path, dir: &Path, args: &[&str], lean_path: bool) -> Result<(), String> {
    let mut command = Command::new(bin);
    command.current_dir(dir);
    command.args(args);
    if lean_path {
        command.env("LEAN_PATH", dir);
    }
    let output = command
        .output()
        .map_err(|err| format!("run {}: {err}", bin.display()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} {} failed: {}{}",
            bin.display(),
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn collect_meta(bin: &Path) -> Meta {
    Meta {
        commit: command_stdout("git", &["rev-parse", "HEAD"]),
        flygraph_version: flygraph_version(bin),
        os: env::consts::OS.to_string(),
        arch: env::consts::ARCH.to_string(),
        cpu: cpu_name(),
        ram: ram_total(),
        rustc: command_stdout("rustc", &["--version"]),
        lean: lean_version(),
        command: command_line(),
    }
}

fn flygraph_version(bin: &Path) -> String {
    let output = Command::new(bin).arg("--version").output();
    match output {
        Ok(out) if out.status.success() => {
            parse_flygraph_version(String::from_utf8_lossy(&out.stdout).trim())
        }
        _ => String::from("unknown"),
    }
}

fn parse_flygraph_version(text: &str) -> String {
    let marker = "\"version\":\"";
    if let Some(start) = text.find(marker) {
        let rest = &text[start + marker.len()..];
        if let Some(end) = rest.find('"') {
            return rest[..end].to_string();
        }
    }
    text.to_string()
}

fn command_stdout(bin: &str, args: &[&str]) -> String {
    match Command::new(bin).args(args).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => String::from("unknown"),
    }
}

fn lean_version() -> String {
    match find_tool("lean") {
        Ok(path) => command_stdout(&path.to_string_lossy(), &["--version"]),
        Err(_) => String::from("unavailable"),
    }
}

fn cpu_name() -> String {
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                return rest.trim().trim_start_matches(':').trim().to_string();
            }
        }
    }
    String::from("unknown")
}

fn ram_total() -> String {
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                return rest.trim().to_string();
            }
        }
    }
    String::from("unknown")
}

fn command_line() -> String {
    env::args().collect::<Vec<_>>().join(" ")
}

fn emit_report(config: &Config, report: &Report) -> Result<(), String> {
    let markdown = render_markdown(report);
    if let Some(path) = &config.markdown_out {
        write_text(path, &markdown)?;
    }
    let json = render_json(report);
    if let Some(path) = &config.json_out {
        write_text(path, &json)?;
    }
    if config.json {
        write_stdout(&json)
    } else if config.markdown_out.is_none() {
        write_stdout(&markdown)
    } else {
        Ok(())
    }
}

fn render_markdown(report: &Report) -> String {
    let mut out = String::new();
    out.push_str("# flygraph scaling baseline\n\n");
    push_meta_markdown(&mut out, &report.meta);
    push_runtime_markdown(&mut out, &report.rows);
    push_ratio_markdown(&mut out, &report.rows);
    if !report.lean_rows.is_empty() {
        push_lean_markdown(&mut out, &report.lean_rows);
    }
    out
}

fn push_meta_markdown(out: &mut String, meta: &Meta) {
    out.push_str("## Metadata\n\n");
    out.push_str("| Field | Value |\n|---|---|\n");
    push_meta_row(out, "commit", &meta.commit);
    push_meta_row(out, "flygraph", &meta.flygraph_version);
    push_meta_row(out, "os", &meta.os);
    push_meta_row(out, "arch", &meta.arch);
    push_meta_row(out, "cpu", &meta.cpu);
    push_meta_row(out, "ram", &meta.ram);
    push_meta_row(out, "rustc", &meta.rustc);
    push_meta_row(out, "lean", &meta.lean);
    push_meta_row(out, "command", &meta.command);
    out.push('\n');
}

fn push_meta_row(out: &mut String, key: &str, value: &str) {
    out.push_str("| ");
    out.push_str(key);
    out.push_str(" | `");
    out.push_str(&value.replace('|', "/"));
    out.push_str("` |\n");
}

fn push_runtime_markdown(out: &mut String, rows: &[SizeRow]) {
    out.push_str("## Runtime scaling\n\n");
    out.push_str("| Events | Ops | batch ms | batch RSS KiB | replay ms | replay RSS KiB | get ms | get RSS KiB | list ms | list RSS KiB | ready ms | ready RSS KiB | set-kind ms | set-kind RSS KiB |\n");
    out.push_str("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for row in rows {
        push_runtime_row(out, row);
    }
    out.push('\n');
}

fn push_runtime_row(out: &mut String, row: &SizeRow) {
    out.push_str("| ");
    out.push_str(&row.size.to_string());
    out.push_str(" | ");
    out.push_str(&row.ops.to_string());
    for metric in &row.metrics {
        out.push_str(" | ");
        out.push_str(&metric.ms.to_string());
        out.push_str(" | ");
        out.push_str(&rss_text(metric.rss_kb));
    }
    out.push_str(" |\n");
}

fn rss_text(rss: Option<u64>) -> String {
    match rss {
        Some(value) => value.to_string(),
        None => String::from("n/a"),
    }
}

fn push_ratio_markdown(out: &mut String, rows: &[SizeRow]) {
    out.push_str("## 2n / n ratios\n\n");
    out.push_str("| Pair | batch | replay | get | list | ready | set-kind |\n");
    out.push_str("|---|---|---|---|---|---|---|\n");
    for (prev, next) in rows.iter().zip(rows.iter().skip(1)) {
        if next.size == prev.size.saturating_mul(2) {
            push_ratio_row(out, prev, next);
        }
    }
    out.push('\n');
}

fn push_ratio_row(out: &mut String, prev: &SizeRow, next: &SizeRow) {
    out.push_str("| ");
    out.push_str(&format_pair(prev.size, next.size));
    for (left, right) in prev.metrics.iter().zip(next.metrics.iter()) {
        out.push_str(" | ");
        out.push_str(&ratio_text(left.ms, right.ms));
    }
    out.push_str(" |\n");
}

fn format_pair(prev: u64, next: u64) -> String {
    format!("{} / {}", short_size(next), short_size(prev))
}

fn short_size(size: u64) -> String {
    if size >= 1000 && size.is_multiple_of(1000) {
        format!("{}k", size / 1000)
    } else {
        size.to_string()
    }
}

fn ratio_text(prev: u64, next: u64) -> String {
    if prev == 0 {
        return String::from("n/a");
    }
    format!("{:.2}x", next as f64 / prev as f64)
}

fn push_lean_markdown(out: &mut String, rows: &[LeanRow]) {
    out.push_str("## Lean proof-check timings\n\n");
    out.push_str("| Step | Seconds |\n|---|---|\n");
    let mut total = 0.0;
    for row in rows {
        out.push_str("| ");
        out.push_str(&row.name);
        out.push_str(" | ");
        out.push_str(&format!("{:.3}", row.seconds));
        out.push_str(" |\n");
        total += row.seconds;
    }
    out.push_str("| total | ");
    out.push_str(&format!("{:.3}", total));
    out.push_str(" |\n\n");
}

fn render_json(report: &Report) -> String {
    let mut out = String::from("{\n");
    push_json_meta(&mut out, &report.meta);
    push_json_rows(&mut out, &report.rows);
    push_json_ratios(&mut out, &report.rows);
    push_json_lean(&mut out, &report.lean_rows);
    out.push_str("}\n");
    out
}

fn push_json_meta(out: &mut String, meta: &Meta) {
    out.push_str("  \"commit\": ");
    out.push_str(&json_string(&meta.commit));
    out.push_str(",\n  \"flygraphVersion\": ");
    out.push_str(&json_string(&meta.flygraph_version));
    out.push_str(",\n  \"os\": ");
    out.push_str(&json_string(&meta.os));
    out.push_str(",\n  \"arch\": ");
    out.push_str(&json_string(&meta.arch));
    out.push_str(",\n  \"cpu\": ");
    out.push_str(&json_string(&meta.cpu));
    out.push_str(",\n  \"ram\": ");
    out.push_str(&json_string(&meta.ram));
    out.push_str(",\n  \"rustc\": ");
    out.push_str(&json_string(&meta.rustc));
    out.push_str(",\n  \"leanVersion\": ");
    out.push_str(&json_string(&meta.lean));
    out.push_str(",\n  \"command\": ");
    out.push_str(&json_string(&meta.command));
    out.push_str(",\n");
}

fn push_json_rows(out: &mut String, rows: &[SizeRow]) {
    out.push_str("  \"sizes\": [\n");
    for (index, row) in rows.iter().enumerate() {
        push_json_size(out, row);
        if index + 1 != rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ],\n");
}

fn push_json_size(out: &mut String, row: &SizeRow) {
    out.push_str("    {\"events\": ");
    out.push_str(&row.size.to_string());
    out.push_str(", \"ops\": ");
    out.push_str(&row.ops.to_string());
    out.push_str(", \"metrics\": {");
    for (index, metric) in row.metrics.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push('"');
        out.push_str(metric.name);
        out.push_str("\": {\"ms\": ");
        out.push_str(&metric.ms.to_string());
        out.push_str(", \"rssKiB\": ");
        out.push_str(&rss_json(metric.rss_kb));
        out.push('}');
    }
    out.push_str("}}");
}

fn rss_json(rss: Option<u64>) -> String {
    match rss {
        Some(value) => value.to_string(),
        None => String::from("null"),
    }
}

fn push_json_ratios(out: &mut String, rows: &[SizeRow]) {
    out.push_str("  \"ratios\": [\n");
    let mut first = true;
    for (prev, next) in rows.iter().zip(rows.iter().skip(1)) {
        if next.size != prev.size.saturating_mul(2) {
            continue;
        }
        if !first {
            out.push_str(",\n");
        }
        first = false;
        push_json_ratio_row(out, prev, next);
    }
    if !first {
        out.push('\n');
    }
    out.push_str("  ],\n");
}

fn push_json_ratio_row(out: &mut String, prev: &SizeRow, next: &SizeRow) {
    out.push_str("    {\"pair\": ");
    out.push_str(&json_string(&format_pair(prev.size, next.size)));
    for (left, right) in prev.metrics.iter().zip(next.metrics.iter()) {
        out.push_str(", \"");
        out.push_str(left.name);
        out.push_str("\": ");
        out.push_str(&ratio_json(left.ms, right.ms));
    }
    out.push('}');
}

fn ratio_json(prev: u64, next: u64) -> String {
    if prev == 0 {
        String::from("null")
    } else {
        format!("{:.4}", next as f64 / prev as f64)
    }
}

fn push_json_lean(out: &mut String, rows: &[LeanRow]) {
    out.push_str("  \"lean\": [\n");
    for (index, row) in rows.iter().enumerate() {
        out.push_str("    {\"name\": ");
        out.push_str(&json_string(&row.name));
        out.push_str(", \"seconds\": ");
        out.push_str(&format!("{:.6}", row.seconds));
        out.push('}');
        if index + 1 != rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
}

fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn write_stdout(text: &str) -> Result<(), String> {
    io::stdout()
        .write_all(text.as_bytes())
        .map_err(|err| format!("write stdout: {err}"))
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))
}

struct WorkDir {
    path: PathBuf,
}

impl WorkDir {
    fn new() -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path =
            env::temp_dir().join(format!("flygraph-scaling-{}-{}", std::process::id(), nanos));
        fs::create_dir_all(&path).map_err(|err| format!("temp dir: {err}"))?;
        Ok(Self { path })
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
