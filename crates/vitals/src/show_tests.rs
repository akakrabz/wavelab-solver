use super::*;

const GB: u64 = 1 << 30;

#[test]
fn bytes_have_three_digits_at_most() {
    let cases = [
        (0, "0 B"),
        (999, "999 B"),
        (1000, "0.977 KB"),
        (1024, "1 KB"),
        (1536, "1.5 KB"),
        (999 * 1024, "999 KB"),
        (1000 * 1024, "0.977 MB"),
        (GB - 1, "1 GB"),
        (3 * GB / 2, "1.5 GB"),
        (12 * GB + 3 * GB / 10, "12.3 GB"),
        (99_990 * GB / 1000, "100 GB"),
        (128 * GB, "128 GB"),
        (2 << 40, "2 TB"),
        (u64::MAX, "16 EB"),
    ];
    for (n, text) in cases {
        assert_eq!(bytes(n), text, "{n}");
    }
}

#[test]
fn numbers_read_well() {
    let texts = [0.0, 0.01, 0.84, 3.0, 9.94, 9.96, 100.0, 1234.4].map(percent);
    let expected = [
        "0 %",
        "under 0.1 %",
        "0.8 %",
        "3 %",
        "9.9 %",
        "10 %",
        "100 %",
        "1234 %",
    ];
    assert_eq!(texts, expected);
    let texts = [0.0, 0.04, 9.44, 59.4, 59.6, 271.0, 3780.0, 200_000.0].map(duration);
    let expected = [
        "0 s",
        "0 s",
        "9.4 s",
        "59 s",
        "1 min 0 s",
        "4 min 31 s",
        "1 h 3 min",
        "2 days 7 h",
    ];
    assert_eq!(texts, expected);
}

#[test]
fn bar_keeps_its_width() {
    assert_eq!(bar(0.0, 4), "░░░░");
    assert_eq!(bar(1.0, 4), "████");
    assert_eq!(bar(0.4375, 8), "███▌░░░░");
    assert_eq!(bar(0.03, 4), "▏░░░");
    assert_eq!(bar(0.5, 0), "");
    for odd in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        7.0,
        0.9999,
    ] {
        assert_eq!(bar(odd, 10).chars().count(), 10, "{odd}");
    }
}

fn system() -> System {
    System {
        os: "CachyOS".into(),
        kernel: "6.18.2-3-cachyos".into(),
        desktop: "KDE Plasma 6.5, Wayland".into(),
        cpu: "13th Gen Intel Core i7-13700K".into(),
        cores: 16,
        efficient_cores: 8,
        threads: 24,
        memory: 62 * GB + 7 * GB / 10,
        memory_free: 31 * GB + GB / 5,
        swap: 8 * GB,
        swap_free: 8 * GB,
        gpus: vec![Gpu {
            name: "NVIDIA GeForce RTX 3060".into(),
            driver: "nvidia 590.48.01".into(),
            memory: 12 * GB,
            memory_used: 3 * GB / 2,
            busy: Some(4.0),
            temperature: Some(41.0),
            power: Some(16.94),
        }],
        ..System::default()
    }
}

#[test]
fn system_lines() {
    assert_eq!(
        system().to_string(),
        "\
System      CachyOS, kernel 6.18.2-3-cachyos
Desktop     KDE Plasma 6.5, Wayland
Processor   13th Gen Intel Core i7-13700K, 16 cores (8 performance and 8 efficient), 24 threads
Memory      31.2 GB of 62.7 GB free
Swap        8 GB of 8 GB free
Graphics    NVIDIA GeForce RTX 3060, driver nvidia 590.48.01
            10.5 GB of 12 GB free, 4 % busy, 41 °C, 16.9 W"
    );
}

#[test]
fn unknown_things_are_not_shown() {
    assert_eq!(System::default().to_string(), "");
    let gpu = Gpu {
        name: "Intel UHD Graphics 770".into(),
        driver: "i915".into(),
        ..Gpu::default()
    };
    let limited = System {
        thread_limit: Some(1.5),
        memory_limit: Some(2 * GB),
        gpus: vec![gpu],
        ..System::default()
    };
    assert_eq!(
        limited.to_string(),
        "\
Limit       this program may use 1.5 threads and 2 GB of memory
Graphics    Intel UHD Graphics 770, driver i915"
    );
}

#[test]
fn odd_names_stay_on_one_line() {
    let mut system = system();
    system.gpus[0].name = " AMD Radeon  RX 6700/6700 XT\n".into();
    let text = system.to_string();
    let line = "Graphics    AMD Radeon RX 6700/6700 XT , driver nvidia 590.48.01";
    assert_eq!(
        text.lines().filter(|found| *found == line).count(),
        1,
        "{text}"
    );
    assert_eq!(text.lines().count(), 7);
}

#[test]
fn usage_lines() {
    let usage = Usage {
        cpu: 400.0,
        cpu_time: 271.0,
        age: 3780.0,
        memory: 2 * GB,
        memory_peak: 5 * GB / 2,
        threads: 31,
        gpu_memory: Some(GB / 2),
        gpu: Some(7.0),
        read: 12 << 20,
        written: 3 << 20,
        children: 4,
        children_cpu: 380.0,
        children_cpu_time: 250.0,
        children_memory: 3 * GB / 2,
        machine_cpu: 27.0,
        machine_memory: 21 * GB,
        machine_threads: 16,
        machine_memory_total: 62 * GB,
    };
    assert_eq!(
        usage.to_string(),
        "\
Processor   400 % of one thread, 25 % of the computer
            4 min 31 s of processor time in the 1 h 3 min since the start
Memory      2 GB, 2.5 GB at most
Graphics    7 % of a card, 512 MB of its memory
Disk        12 MB read, 3 MB written
Threads     31
Children    4 processes, 380 % of one thread, 1.5 GB of the memory
Computer    27 % busy, 21 GB of 62 GB memory in use"
    );
    let idle = Usage {
        gpu: Some(0.0),
        gpu_memory: Some(0),
        ..Usage::default()
    };
    assert_eq!(
        idle.to_string(),
        "\
Processor   0 % of one thread
            0 s of processor time in the 0 s since the start
Memory      0 B, 0 B at most
Graphics    not used
Threads     0
Computer    0 % busy"
    );
}
