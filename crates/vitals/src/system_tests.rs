use super::*;
use crate::fake_root::FakeRoot;

/// Two performance cores with two threads each, then four efficient ones.
fn hybrid(name: &str) -> FakeRoot {
    let model = "13th Gen Intel(R) Core(TM) i7-13700K";
    let cpuinfo: String = (0..8)
        .map(|i| format!("processor\t: {i}\nmodel name\t: {model}\n\n"))
        .collect();
    let root = FakeRoot::new(
        name,
        &[
            ("etc/os-release", "NAME=\"CachyOS Linux\"\nPRETTY_NAME=\"CachyOS\"\n"),
            ("proc/sys/kernel/osrelease", "6.18.2-3-cachyos\n"),
            ("proc/cpuinfo", &cpuinfo),
            ("proc/meminfo", "MemTotal: 33554432 kB\nMemAvailable: 16777216 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n"),
            ("proc/self/status", "Name:\tapp\nCpus_allowed:\tff\nCpus_allowed_list:\t0-7\n"),
            ("proc/self/cgroup", "0::/user.slice/app.scope\n"),
            ("sys/devices/system/cpu/online", "0-7\n"),
            ("sys/devices/cpu_core/cpus", "0-3\n"),
            ("sys/devices/cpu_atom/cpus", "4-7\n"),
            ("usr/share/wayland-sessions/plasma.desktop", "[Desktop Entry]\nName=Plasma (Wayland)\nX-KDE-PluginInfo-Version=6.5.4\n"),
        ],
    );
    for (cpu, siblings) in ["0-1", "0-1", "2-3", "2-3", "4", "5", "6", "7"]
        .iter()
        .enumerate()
    {
        root.write(
            &format!("sys/devices/system/cpu/cpu{cpu}/topology/core_cpus_list"),
            &format!("{siblings}\n"),
        );
    }
    root
}

fn kde(name: &str) -> Option<String> {
    let variables = [
        ("XDG_CURRENT_DESKTOP", "KDE"),
        ("XDG_SESSION_TYPE", "wayland"),
    ];
    variables.iter().find(|v| v.0 == name).map(|v| v.1.into())
}

#[test]
fn hybrid_desktop() {
    let system = System::at(&hybrid("hybrid"), &kde);
    assert_eq!(
        system.to_string(),
        "\
System      CachyOS, kernel 6.18.2-3-cachyos
Desktop     KDE Plasma 6.5, Wayland
Processor   13th Gen Intel Core i7-13700K, 6 cores (2 performance and 4 efficient), 8 threads
Memory      16 GB of 32 GB free"
    );
    assert_eq!((system.thread_limit, system.memory_limit), (None, None));
}

#[test]
fn limits() {
    let root = hybrid("limits");
    root.write("sys/fs/cgroup/user.slice/app.scope/cpu.max", "max 100000\n");
    root.write("sys/fs/cgroup/user.slice/app.scope/memory.max", "max\n");
    let read = || {
        let system = System::at(&root, &kde);
        (system.thread_limit, system.memory_limit)
    };
    assert_eq!(read(), (None, None));
    // the group above counts too
    root.write("sys/fs/cgroup/user.slice/cpu.max", "250000 100000\n");
    root.write("sys/fs/cgroup/user.slice/memory.max", "4294967296\n");
    assert_eq!(read(), (Some(2.5), Some(4 << 30)));
    root.write("proc/self/status", "Cpus_allowed_list:\t1,3\n");
    assert_eq!(read().0, Some(2.0));

    let root = hybrid("limits-v1");
    root.write(
        "proc/self/cgroup",
        "5:memory:/docker/abc\n3:cpu,cpuacct:/docker/abc\n0::/../..\n",
    );
    root.write("sys/fs/cgroup/memory/memory.limit_in_bytes", "1073741824\n");
    root.write("sys/fs/cgroup/cpu/cpu.cfs_quota_us", "50000\n");
    root.write("sys/fs/cgroup/cpu/cpu.cfs_period_us", "100000\n");
    let system = System::at(&root, &kde);
    assert_eq!(
        (system.thread_limit, system.memory_limit),
        (Some(0.5), Some(1 << 30))
    );
    // version 1 writes a huge number for no limit
    root.write(
        "sys/fs/cgroup/memory/memory.limit_in_bytes",
        "9223372036854771712\n",
    );
    root.write("sys/fs/cgroup/cpu/cpu.cfs_quota_us", "-1\n");
    let system = System::at(&root, &kde);
    assert_eq!((system.thread_limit, system.memory_limit), (None, None));
}

#[test]
fn an_empty_computer_is_no_panic() {
    let system = System::at(&FakeRoot::new("empty", &[]), &|_| None);
    assert_eq!(system.to_string(), "System      Linux");
}

#[test]
fn this_computer() {
    let system = System::read();
    println!("{system}");
    assert!(!system.kernel.is_empty() && system.cores > 0 && system.threads >= system.cores);
    assert!(system.memory > system.memory_free && system.memory_free > 0);
}
