#![forbid(unsafe_code)]
//! SigmaOS-kernel-memory-accounting: real kernel memory accounting.
//!
//! Reads `/proc/meminfo` (system-wide) and cgroup v2 memory
//! controllers (`memory.current`, `memory.max`, `memory.stat`,
//! `memory.events`) for per-cgroup accounting. Inspired by
//! `free`, `slabtop`, and systemd-cgtop conventions.
//!
//! Env overrides (tests):
//!   SIGMAOS_MEMINFO      — meminfo path (default /proc/meminfo)
//!   SIGMAOS_CGROUP_ROOT  — cgroup2 mount (default /sys/fs/cgroup)

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// System memory snapshot from /proc/meminfo (kB values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub total_kb: u64,
    pub free_kb: u64,
    pub available_kb: u64,
    pub buffers_kb: u64,
    pub cached_kb: u64,
    pub swap_cached_kb: u64,
    pub active_kb: u64,
    pub inactive_kb: u64,
    pub active_anon_kb: u64,
    pub inactive_anon_kb: u64,
    pub active_file_kb: u64,
    pub inactive_file_kb: u64,
    pub unevictable_kb: u64,
    pub mlocked_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
    pub dirty_kb: u64,
    pub writeback_kb: u64,
    pub anon_pages_kb: u64,
    pub mapped_kb: u64,
    pub shmem_kb: u64,
    pub k_reclaimable_kb: u64,
    pub slab_kb: u64,
    pub kernel_stack_kb: u64,
    pub page_tables_kb: u64,
    pub committed_as_kb: u64,
    pub vmalloc_used_kb: u64,
    pub percpu_kb: u64,
    pub hardware_corrupted_kb: u64,
}

impl MemInfo {
    /// Used = total - available (kernel's own estimate).
    pub fn used_kb(&self) -> u64 {
        self.total_kb.saturating_sub(self.available_kb)
    }

    /// Used% of total.
    pub fn used_pct(&self) -> f64 {
        if self.total_kb == 0 {
            0.0
        } else {
            self.used_kb() as f64 * 100.0 / self.total_kb as f64
        }
    }

    pub fn swap_used_kb(&self) -> u64 {
        self.swap_total_kb.saturating_sub(self.swap_free_kb)
    }

    pub fn swap_used_pct(&self) -> f64 {
        if self.swap_total_kb == 0 {
            0.0
        } else {
            self.swap_used_kb() as f64 * 100.0 / self.swap_total_kb as f64
        }
    }
}

/// Parse /proc/meminfo content.
pub fn parse_meminfo(text: &str) -> MemInfo {
    let mut m = MemInfo::default();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let num: u64 = rest
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        match key.trim() {
            "MemTotal" => m.total_kb = num,
            "MemFree" => m.free_kb = num,
            "MemAvailable" => m.available_kb = num,
            "Buffers" => m.buffers_kb = num,
            "Cached" => m.cached_kb = num,
            "SwapCached" => m.swap_cached_kb = num,
            "Active" => m.active_kb = num,
            "Inactive" => m.inactive_kb = num,
            "Active(anon)" => m.active_anon_kb = num,
            "Inactive(anon)" => m.inactive_anon_kb = num,
            "Active(file)" => m.active_file_kb = num,
            "Inactive(file)" => m.inactive_file_kb = num,
            "Unevictable" => m.unevictable_kb = num,
            "Mlocked" => m.mlocked_kb = num,
            "SwapTotal" => m.swap_total_kb = num,
            "SwapFree" => m.swap_free_kb = num,
            "Dirty" => m.dirty_kb = num,
            "Writeback" => m.writeback_kb = num,
            "AnonPages" => m.anon_pages_kb = num,
            "Mapped" => m.mapped_kb = num,
            "Shmem" => m.shmem_kb = num,
            "KReclaimable" => m.k_reclaimable_kb = num,
            "Slab" => m.slab_kb = num,
            "KernelStack" => m.kernel_stack_kb = num,
            "PageTables" => m.page_tables_kb = num,
            "Committed_AS" => m.committed_as_kb = num,
            "VmallocUsed" => m.vmalloc_used_kb = num,
            "Percpu" => m.percpu_kb = num,
            "HardwareCorrupted" => m.hardware_corrupted_kb = num,
            _ => {}
        }
    }
    m
}

fn meminfo_path() -> PathBuf {
    std::env::var_os("SIGMAOS_MEMINFO")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/proc/meminfo"))
}

/// Read live /proc/meminfo.
pub fn meminfo() -> Result<MemInfo, std::io::Error> {
    Ok(parse_meminfo(&fs::read_to_string(meminfo_path())?))
}

// ---------- cgroup v2 ----------

fn cgroup_root() -> PathBuf {
    std::env::var_os("SIGMAOS_CGROUP_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/fs/cgroup"))
}

/// Per-cgroup memory accounting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CgroupMem {
    pub path: PathBuf,
    /// memory.current — current usage bytes.
    pub current_bytes: Option<u64>,
    /// memory.max — limit bytes ("max" → None).
    pub max_bytes: Option<u64>,
    /// memory.high if present.
    pub high_bytes: Option<u64>,
    /// memory.stat key subset.
    pub stat: BTreeMap<String, u64>,
    /// memory.events (low/high/max/oom/oom_kill counts).
    pub events: BTreeMap<String, u64>,
}

impl CgroupMem {
    /// Usage fraction of max (None if unlimited or unknown).
    pub fn used_pct(&self) -> Option<f64> {
        match (self.current_bytes, self.max_bytes) {
            (Some(cur), Some(max)) if max > 0 => Some(cur as f64 * 100.0 / max as f64),
            _ => None,
        }
    }
}

fn read_u64_file(p: &Path) -> Option<u64> {
    fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// Parse memory.stat / memory.events style "key value" lines.
pub fn parse_kv_stat(text: &str) -> BTreeMap<String, u64> {
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if let (Some(k), Some(v)) = (it.next(), it.next()) {
            if let Ok(n) = v.parse() {
                map.insert(k.to_string(), n);
            }
        }
    }
    map
}

/// Read memory accounting for a cgroup dir.
pub fn cgroup_mem(dir: &Path) -> CgroupMem {
    let mut c = CgroupMem {
        path: dir.to_path_buf(),
        ..Default::default()
    };
    c.current_bytes = read_u64_file(&dir.join("memory.current"));
    c.max_bytes = fs::read_to_string(dir.join("memory.max"))
        .ok()
        .and_then(|s| {
            let t = s.trim();
            if t == "max" {
                None
            } else {
                t.parse().ok()
            }
        });
    c.high_bytes = read_u64_file(&dir.join("memory.high"));
    if let Ok(text) = fs::read_to_string(dir.join("memory.stat")) {
        c.stat = parse_kv_stat(&text);
    }
    if let Ok(text) = fs::read_to_string(dir.join("memory.events")) {
        c.events = parse_kv_stat(&text);
    }
    c
}

/// Current process's cgroup (from /proc/self/cgroup).
pub fn self_cgroup_path() -> Option<PathBuf> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    for line in text.lines() {
        // "0::/user.slice/..."
        if let Some(rest) = line.strip_prefix("0::") {
            let rel = rest.trim();
            if rel == "/" {
                return Some(cgroup_root());
            }
            return Some(cgroup_root().join(rel.trim_start_matches('/')));
        }
    }
    None
}

/// Memory accounting for the current cgroup.
pub fn self_mem() -> Option<CgroupMem> {
    self_cgroup_path().map(|p| cgroup_mem(&p))
}

/// Walk cgroup tree (depth-limited) collecting memory stats.
pub fn tree_mem(depth: usize) -> Vec<CgroupMem> {
    let mut out = Vec::new();
    let root = cgroup_root();
    walk(&root, 0, depth, &mut out);
    out
}

fn walk(dir: &Path, level: usize, max_depth: usize, out: &mut Vec<CgroupMem>) {
    if level > max_depth {
        return;
    }
    out.push(cgroup_mem(dir));
    if level == max_depth {
        return;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        let mut subs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subs.sort();
        for s in subs {
            walk(&s, level + 1, max_depth, out);
        }
    }
}

/// Human-readable bytes.
pub fn human_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMINFO: &str = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:    8192000 kB
Buffers:          512000 kB
Cached:          4096000 kB
SwapCached:            0 kB
Active:          6144000 kB
Inactive:        4096000 kB
SwapTotal:       2097152 kB
SwapFree:        1048576 kB
Dirty:              1024 kB
AnonPages:       2048000 kB
Slab:             512000 kB
KernelStack:       16384 kB
PageTables:        65536 kB
Committed_AS:   12288000 kB
";

    #[test]
    fn test_parse_meminfo() {
        let m = parse_meminfo(MEMINFO);
        assert_eq!(m.total_kb, 16384000);
        assert_eq!(m.available_kb, 8192000);
        assert_eq!(m.used_kb(), 8192000);
        assert!((m.used_pct() - 50.0).abs() < 0.01);
        assert_eq!(m.swap_used_kb(), 1048576);
        assert_eq!(m.slab_kb, 512000);
    }

    #[test]
    fn test_cgroup_fixture() {
        let dir = std::env::temp_dir().join(format!("sigmaos-memcg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("memory.current"), "104857600\n").unwrap();
        fs::write(dir.join("memory.max"), "1073741824\n").unwrap();
        fs::write(
            dir.join("memory.stat"),
            "anon 52428800\nfile 41943040\nkernel 1048576\n",
        )
        .unwrap();
        fs::write(
            dir.join("memory.events"),
            "low 0\nhigh 0\nmax 2\noom 1\noom_kill 0\n",
        )
        .unwrap();
        let c = cgroup_mem(&dir);
        assert_eq!(c.current_bytes, Some(104857600));
        assert_eq!(c.max_bytes, Some(1073741824));
        assert_eq!(c.stat.get("anon"), Some(&52428800));
        assert_eq!(c.events.get("oom"), Some(&1));
        assert_eq!(c.used_pct(), Some(9.765625));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_kv_stat() {
        let m = parse_kv_stat("a 1\nb 22\n");
        assert_eq!(m.get("b"), Some(&22));
    }
}
