#![forbid(unsafe_code)]
//! SigmaOS-kernel-memory-accounting CLI.
//!
//!   kmem info                 /proc/meminfo summary (free-style)
//!   kmem detail               Full meminfo fields
//!   kmem self                 Current cgroup memory
//!   kmem tree [DEPTH]         cgroup tree memory (default depth 2)
//!
//! Env: SIGMAOS_MEMINFO, SIGMAOS_CGROUP_ROOT.

use std::process::ExitCode;

use kernel_memory_accounting::{human_bytes, meminfo, self_mem, tree_mem, MemInfo};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-kernel-memory-accounting: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-kernel-memory-accounting <command>\n\
         \n\
         commands:\n\
         \x20 info\n\
         \x20 detail\n\
         \x20 self\n\
         \x20 tree [DEPTH]";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn kb(b: u64) -> u64 {
    b * 1024
}

fn print_info(m: &MemInfo) {
    println!("               total        used        free      shared  buff/cache   available");
    println!(
        "Mem:        {:>10} {:>10} {:>10} {:>10} {:>10} {:>10}",
        human_bytes(kb(m.total_kb)),
        human_bytes(kb(m.used_kb())),
        human_bytes(kb(m.free_kb)),
        human_bytes(kb(m.shmem_kb)),
        human_bytes(kb(m.buffers_kb + m.cached_kb)),
        human_bytes(kb(m.available_kb)),
    );
    println!(
        "Swap:       {:>10} {:>10} {:>10}",
        human_bytes(kb(m.swap_total_kb)),
        human_bytes(kb(m.swap_used_kb())),
        human_bytes(kb(m.swap_free_kb)),
    );
}

fn print_detail(m: &MemInfo) {
    println!("MemTotal:          {}", human_bytes(kb(m.total_kb)));
    println!("MemFree:           {}", human_bytes(kb(m.free_kb)));
    println!("MemAvailable:      {}", human_bytes(kb(m.available_kb)));
    println!("Buffers:           {}", human_bytes(kb(m.buffers_kb)));
    println!("Cached:            {}", human_bytes(kb(m.cached_kb)));
    println!("SwapCached:        {}", human_bytes(kb(m.swap_cached_kb)));
    println!("Active:            {}", human_bytes(kb(m.active_kb)));
    println!("Inactive:          {}", human_bytes(kb(m.inactive_kb)));
    println!("Active(anon):      {}", human_bytes(kb(m.active_anon_kb)));
    println!("Inactive(anon):    {}", human_bytes(kb(m.inactive_anon_kb)));
    println!("Active(file):      {}", human_bytes(kb(m.active_file_kb)));
    println!("Inactive(file):    {}", human_bytes(kb(m.inactive_file_kb)));
    println!("Unevictable:       {}", human_bytes(kb(m.unevictable_kb)));
    println!("Mlocked:           {}", human_bytes(kb(m.mlocked_kb)));
    println!("SwapTotal:         {}", human_bytes(kb(m.swap_total_kb)));
    println!("SwapFree:          {}", human_bytes(kb(m.swap_free_kb)));
    println!("Dirty:             {}", human_bytes(kb(m.dirty_kb)));
    println!("Writeback:         {}", human_bytes(kb(m.writeback_kb)));
    println!("AnonPages:         {}", human_bytes(kb(m.anon_pages_kb)));
    println!("Mapped:            {}", human_bytes(kb(m.mapped_kb)));
    println!("Shmem:             {}", human_bytes(kb(m.shmem_kb)));
    println!("KReclaimable:      {}", human_bytes(kb(m.k_reclaimable_kb)));
    println!("Slab:              {}", human_bytes(kb(m.slab_kb)));
    println!("KernelStack:       {}", human_bytes(kb(m.kernel_stack_kb)));
    println!("PageTables:        {}", human_bytes(kb(m.page_tables_kb)));
    println!("Committed_AS:      {}", human_bytes(kb(m.committed_as_kb)));
    println!("VmallocUsed:       {}", human_bytes(kb(m.vmalloc_used_kb)));
    println!("Percpu:            {}", human_bytes(kb(m.percpu_kb)));
    println!(
        "HardwareCorrupted: {}",
        human_bytes(kb(m.hardware_corrupted_kb))
    );
}

fn print_cgroup(c: &kernel_memory_accounting::CgroupMem) {
    let rel = c
        .path
        .strip_prefix(
            std::env::var("SIGMAOS_CGROUP_ROOT").unwrap_or_else(|_| "/sys/fs/cgroup".into()),
        )
        .unwrap_or(&c.path);
    let cur = c
        .current_bytes
        .map(human_bytes)
        .unwrap_or_else(|| "-".into());
    let max = c.max_bytes.map(human_bytes).unwrap_or_else(|| "max".into());
    let pct = c
        .used_pct()
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "-".into());
    println!("{}\t{}\t{}\t{}", rel.display(), cur, max, pct);
    if !c.events.is_empty() {
        let oom = c.events.get("oom_kill").copied().unwrap_or(0);
        if oom > 0 {
            println!("  oom_kill events: {}", oom);
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        help();
    }
    match args[0].as_str() {
        "info" => match meminfo() {
            Ok(m) => {
                print_info(&m);
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "detail" => match meminfo() {
            Ok(m) => {
                print_detail(&m);
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "self" => match self_mem() {
            Some(c) => {
                print_cgroup(&c);
                ExitCode::SUCCESS
            }
            None => fail("cannot determine own cgroup"),
        },
        "tree" => {
            let depth: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2);
            let nodes = tree_mem(depth);
            if nodes.is_empty() {
                return fail("no cgroup memory files found");
            }
            for c in &nodes {
                print_cgroup(c);
            }
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
