use super::*;

const RYZEN: &str = "\
processor\t: 0
vendor_id\t: AuthenticAMD
model name\t: AMD Ryzen 7 5800X 8-Core Processor
physical id\t: 0
siblings\t: 4
core id\t\t: 0
cpu cores\t: 2

processor\t: 1
model name\t: AMD Ryzen 7 5800X 8-Core Processor
physical id\t: 0
core id\t\t: 1

processor\t: 2
model name\t: AMD Ryzen 7 5800X 8-Core Processor
physical id\t: 0
core id\t\t: 0

processor\t: 3
model name\t: AMD Ryzen 7 5800X 8-Core Processor
physical id\t: 0
core id\t\t: 1
";

#[test]
fn processor_names() {
    let named = |name: &str| cpu_name(&format!("processor\t: 0\nmodel name\t: {name}\n"));
    assert_eq!(cpu_name(RYZEN), "AMD Ryzen 7 5800X");
    let cases = [
        (
            "Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz",
            "Intel Core i7-9700K",
        ),
        (
            "13th Gen Intel(R) Core(TM) i7-13700K",
            "13th Gen Intel Core i7-13700K",
        ),
        ("Intel(R) Core(TM) Ultra 7 155H", "Intel Core Ultra 7 155H"),
        (
            "AMD Ryzen 9 7940HS w/ Radeon 780M Graphics",
            "AMD Ryzen 9 7940HS",
        ),
        (
            "AMD Ryzen 7 5700G with Radeon Graphics",
            "AMD Ryzen 7 5700G",
        ),
        ("AMD FX(tm)-8350 Eight-Core Processor", "AMD FX-8350"),
        ("Intel(R) Xeon(R) Processor @ 2.30GHz", "Intel Xeon"),
    ];
    for (raw, name) in cases {
        assert_eq!(named(raw), name);
    }
    assert_eq!(cpu_name("processor\t: 0\nCPU implementer\t: 0x41\n"), "");
    assert_eq!(cpuinfo_cores(RYZEN), 2);
    assert_eq!(cpuinfo_cores("processor\t: 0\n"), 0);
}

#[test]
fn operating_system_names() {
    let cachy = "NAME=\"CachyOS Linux\"\nPRETTY_NAME=\"CachyOS\"\nID=cachyos\n";
    assert_eq!(os_name(cachy), "CachyOS");
    assert_eq!(os_name("NAME=Fedora\nVERSION_ID=43\n"), "Fedora 43");
    assert_eq!(os_name("PRETTY_NAME='Odd \\\"one\\\"'\n"), "Odd \"one\"");
    assert_eq!(os_name("PRETTY_NAME=\"\nNAME=\"\"\n"), "\"");
    assert_eq!(os_name(""), "");
}

#[test]
fn memory_of_the_computer() {
    let text = "MemTotal:       65739324 kB\nMemFree:         1000000 kB\nMemAvailable:   32715571 kB\n\
        Buffers:            1024 kB\nCached:          2000000 kB\nSwapTotal:       8388604 kB\nSwapFree:        8000000 kB\n";
    assert_eq!(
        memory(text),
        [65739324, 32715571, 8388604, 8000000].map(|kb| kb * 1024)
    );
    let old = text.replace("MemAvailable", "Other");
    assert_eq!(memory(&old)[1], 3001024 * 1024);
    assert_eq!(memory("MemTotal: lots\n"), [0; 4]);
}

#[test]
fn work_of_the_computer() {
    let text = "cpu  103404 10 4439 104744 5111 0 87 179 5000 0\ncpu0 51777 0 2093 52120 2863 0 11 93 0 0\n\
        cpu1 51626 0 2345 52624 2248 0 75 85 0 0\nintr 532046 0 0\nctxt 501007\n";
    let busy = 103404 + 10 + 4439 + 87 + 179;
    assert_eq!(
        ticks(text),
        Some(Ticks {
            busy,
            all: busy + 104744 + 5111,
            threads: 2
        })
    );
    assert_eq!(
        ticks("cpu  1 2 3 4\n"),
        Some(Ticks {
            busy: 6,
            all: 10,
            threads: 0
        })
    );
    assert_eq!(ticks(""), None);
    assert_eq!(ticks("cpu  1 2\n"), None);
}

#[test]
fn process_with_an_ugly_name() {
    let text =
        "4242 (Web) (Content 1 R 2) S 28380 4242 28380 0 -1 4194304 96 77 1 0 250 50 1200 34 20 0 \
        17 0 109167 2957312 382 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0\n";
    let expected = Stat {
        pid: 4242,
        parent: 28380,
        session: 28380,
        ended: false,
        own: 300,
        waited: 1234,
        threads: 17,
        start: 109167,
        pages: 382,
    };
    assert_eq!(Stat::parse(text), Some(expected));
    assert!(Stat::parse(&text.replace(") S ", ") Z ")).unwrap().ended);
    // clocks may be odd in virtual machines
    assert_eq!(
        Stat::parse(&text.replace(" 1200 34 ", " -1200 34 "))
            .unwrap()
            .waited,
        34
    );
    for broken in ["", "4242", "4242 (cat", "4242 (cat) R 1 2", "x (cat) R"] {
        assert_eq!(Stat::parse(broken), None, "{broken}");
    }
}

#[test]
fn small_files() {
    let rollup =
        "555c77e07000-7ffce2f2b000 ---p 00000000 00:00 0                          [rollup]\n\
        Rss:                1672 kB\nPss:                 300 kB\nPss_Dirty:           148 kB\n";
    assert_eq!(kilobytes(rollup, "Pss"), Some(300 * 1024));
    assert_eq!(kilobytes(rollup, "Swap"), None);
    let io =
        "rchar: 4924\nwchar: 0\nread_bytes: 8192\nwrite_bytes: 4096\ncancelled_write_bytes: 0\n";
    assert_eq!(disk(io), [8192, 4096]);
    assert_eq!(disk(""), [0, 0]);
    assert_eq!(
        number_list("0-3,8, 10-11\n")
            .into_iter()
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 8, 10, 11]
    );
    assert!(number_list("").is_empty() && number_list("3-1,x,0-99999999999").is_empty());
    assert_eq!(quota("150000 100000\n"), Some(1.5));
    assert_eq!(quota("max 100000\n"), None);
    assert_eq!(quota("1000 0\n"), None);
    let v1 = "12:cpu,cpuacct:/docker/a:b\n0::/user.slice\nnonsense\n";
    assert_eq!(
        groups(v1),
        [("cpu,cpuacct", "/docker/a:b"), ("", "/user.slice")]
    );
}

const AMDGPU: &str = "\
pos:\t0
flags:\t02100002
mnt_id:\t27
ino:\t1017
drm-driver:\tamdgpu
drm-client-id:\t42
drm-pdev:\t0000:03:00.0
pasid:\t32770
drm-total-cpu:\t0
drm-total-gtt:\t24 MiB
drm-shared-vram:\t16 MiB
drm-total-vram:\t512 MiB
drm-resident-vram:\t300 MiB
drm-memory-vram:\t307200 KiB
drm-memory-gtt: \t24576 KiB
amd-evicted-vram:\t0 KiB
amd-requested-vram:\t524288 KiB
drm-engine-gfx:\t2000000000 ns
drm-engine-compute:\t500000000 ns
";

const I915: &str = "\
drm-driver:\ti915
drm-client-id:\t7
drm-pdev:\t0000:00:02.0
drm-total-system0:\t120 MiB
drm-shared-system0:\t8 MiB
drm-active-system0:\t0
drm-resident-system0:\t100 MiB
drm-engine-render:\t9288864723 ns
drm-engine-copy:\t2035071108 ns
drm-engine-video:\t1000000000 ns
drm-engine-capacity-video:\t2
drm-engine-video-enhance:\t0 ns
";

const XE: &str = "\
drm-driver:\txe
drm-client-id:\t3
drm-pdev:\t0000:0a:00.0
drm-total-system:\t4 MiB
drm-total-vram0:\t64 MiB
drm-resident-vram0:\t60 MiB
drm-resident-stolen:\t0
drm-cycles-rcs:\t28257900
drm-total-cycles-rcs:\t7655183225
drm-cycles-vcs:\t0
drm-total-cycles-vcs:\t7655183225
drm-engine-capacity-vcs:\t2
";

fn busy(before: &str, now: &str, seconds: f64) -> Vec<(String, i64)> {
    let (before, now) = (Client::parse(before).unwrap(), Client::parse(now).unwrap());
    let parts = now.busy_since(&before, seconds);
    let mut parts: Vec<_> = parts
        .map(|(n, p)| (n.to_owned(), p.round() as i64))
        .filter(|p| p.1 != 0)
        .collect();
    parts.sort();
    parts
}

#[test]
fn graphics_memory_counts_once() {
    let amd = Client::parse(AMDGPU).unwrap();
    assert_eq!((amd.device.as_str(), amd.id), ("0000:03:00.0", 42));
    assert_eq!(amd.memory, Some(300 << 20));
    let old = "drm-driver:\tamdgpu\ndrm-client-id:\t42\ndrm-memory-vram:\t2048 KiB\n";
    assert_eq!(Client::parse(old).unwrap().memory, Some(2 << 20));
    // built-in graphics use the computer's memory
    assert_eq!(Client::parse(I915).unwrap().memory, None);
    assert_eq!(Client::parse(XE).unwrap().memory, Some(60 << 20));
    let arc = I915.replace("system0", "local0");
    assert_eq!(Client::parse(&arc).unwrap().memory, Some(100 << 20));
    assert_eq!(Client::parse("pos:\t0\nflags:\t02\n"), None);
    assert_eq!(Client::parse("drm-driver:\tnvidia-drm\n"), None);
}

#[test]
fn graphics_engines() {
    let later = AMDGPU.replace("2000000000 ns", "2250000000 ns");
    assert_eq!(busy(AMDGPU, &later, 0.5), [("gfx".into(), 50)]);
    // two alike engines, one of them busy
    let later = I915.replace("video:\t1000000000", "video:\t2000000000");
    assert_eq!(busy(I915, &later, 1.0), [("video".into(), 50)]);
    let later = XE
        .replace("28257900", "29257900")
        .replace("7655183225", "7659183225");
    assert_eq!(busy(XE, &later, 1.0), [("rcs".into(), 25)]);
    // nothing to divide by, and a number that went back
    assert_eq!(busy(XE, XE, 1.0), []);
    let less = AMDGPU.replace("2000000000 ns", "1000 ns");
    assert_eq!(busy(AMDGPU, &less, 1.0), []);
    let kept = Client::parse(&less)
        .unwrap()
        .never_less_than(&Client::parse(AMDGPU).unwrap());
    assert_eq!(kept.engines["gfx"].nanoseconds, Some(2_000_000_000));
}

#[test]
fn card_names() {
    let ids = "# comment\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t73df  Navi 22 [Radeon RX 6700 XT]\n\
        \t\t1002 0e36  Radeon RX 6700 XT 12G\n10de  NVIDIA Corporation\n\t2504  GA106 [GeForce RTX 3060 Lite Hash Rate]\n\
        1a03  ASPEED Technology, Inc.\n\t2000  ASPEED Graphics Family\n8086  Intel Corporation\n\
        \ta780  Raptor Lake-S GT1 [UHD Graphics 770]\n\ta781  Raptor Lake-S UHD Graphics\n";
    let name = |vendor, device| card_name(ids, vendor, device);
    assert_eq!(
        name(0x10de, 0x2504),
        "NVIDIA GeForce RTX 3060 Lite Hash Rate"
    );
    assert_eq!(name(0x1002, 0x73df), "AMD Radeon RX 6700 XT");
    assert_eq!(name(0x8086, 0xa780), "Intel UHD Graphics 770");
    assert_eq!(name(0x8086, 0xa781), "Intel Raptor Lake-S UHD Graphics");
    assert_eq!(
        name(0x1a03, 0x2000),
        "ASPEED Technology, Inc. ASPEED Graphics Family"
    );
    // the number belongs to another maker
    assert_eq!(name(0x1002, 0x2504), "AMD graphics 1002:2504");
    assert_eq!(card_name("", 0x1234, 0x1111), "Graphics 1234:1111");

    let amd = "# List of AMDGPU IDs\n1.0.0\n73DF,\tC1,\tAMD Radeon RX 6700 XT\n73DF,\tC3,\tAMD Radeon RX 6800M\n\
        15D8,\tC1,\tAMD Radeon(TM) Vega 10 Graphics\n";
    assert_eq!(amd_name(amd, 0x73df, 0xc3).unwrap(), "AMD Radeon RX 6800M");
    assert_eq!(
        amd_name(amd, 0x15d8, 0xc1).unwrap(),
        "AMD Radeon Vega 10 Graphics"
    );
    assert_eq!(amd_name(amd, 0x73df, 0x00), None);
}

#[test]
fn desktops() {
    let session = |variables: &[(&str, &str)], plasma: Option<&str>| {
        let get = |name: &str| {
            variables
                .iter()
                .find(|v| v.0 == name)
                .map(|v| v.1.to_owned())
        };
        desktop(&get, plasma.map(Into::into))
    };
    let kde = [
        ("XDG_CURRENT_DESKTOP", "KDE"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("KDE_SESSION_VERSION", "6"),
    ];
    assert_eq!(session(&kde, Some("6.5.4")), "KDE Plasma 6.5, Wayland");
    assert_eq!(session(&kde, None), "KDE Plasma 6, Wayland");
    assert_eq!(session(&kde[..2], None), "KDE, Wayland");
    let gnome = [
        ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ("XDG_SESSION_TYPE", "x11"),
    ];
    assert_eq!(session(&gnome, Some("6.5.4")), "GNOME, X11");
    assert_eq!(
        session(
            &[
                ("XDG_CURRENT_DESKTOP", "Hyprland"),
                ("WAYLAND_DISPLAY", "wayland-1")
            ],
            None
        ),
        "Hyprland, Wayland"
    );
    assert_eq!(
        session(
            &[("XDG_CURRENT_DESKTOP", "X-Cinnamon"), ("DISPLAY", ":0")],
            None
        ),
        "Cinnamon, X11"
    );
    assert_eq!(session(&[("DISPLAY", ":0")], None), "X11");
    assert_eq!(session(&[("XDG_SESSION_TYPE", "tty")], None), "");
}
