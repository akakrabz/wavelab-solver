use super::*;
use crate::fake_root::FakeRoot;
use crate::nvml::tests::fake;

const NVIDIA_SLOT: &str = "0000:01:00.0";
const AMD_SLOT: &str = "0000:03:00.0";
const IDS: &str = "10de  NVIDIA Corporation\n\t2504  GA106 [GeForce RTX 3060 Lite Hash Rate]\n\
    8086  Intel Corporation\n\ta780  Raptor Lake-S GT1 [UHD Graphics 770]\n";

fn client(id: u32, vram: u32, gfx: u64) -> String {
    format!(
        "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t{id}\ndrm-pdev:\t{AMD_SLOT}\n\
         drm-memory-vram:\t{vram} KiB\ndrm-engine-gfx:\t{gfx} ns\n"
    )
}

fn amd(name: &str, state: &str) -> FakeRoot {
    let ids = "73DF,\tC1,\tAMD Radeon RX 6700 XT\n";
    FakeRoot::new(name, &[("usr/share/libdrm/amdgpu.ids", ids)]).card(
        AMD_SLOT,
        "1002:73DF",
        "amdgpu",
        &[
            ("revision", "0xc1\n"),
            ("mem_info_vram_total", "12868124672\n"),
            ("mem_info_vram_used", "1073741824\n"),
            ("gpu_busy_percent", "12\n"),
            ("hwmon/hwmon3/temp1_input", "47000\n"),
            ("hwmon/hwmon3/power1_average", "31500000\n"),
            ("power/runtime_status", state),
            ("drm/card1/dev", ""),
            ("drm/renderD128/dev", ""),
        ],
    )
}

#[test]
fn cards_from_the_kernel() {
    let root = amd("kernel", "active\n").card("0000:00:02.0", "8086:A780", "i915", &[]);
    root.write("usr/share/hwdata/pci.ids", IDS);
    root.write("sys/bus/pci/devices/0000:00:1f.3/class", "0x040300\n");
    let cards = describe(&root);
    assert_eq!(cards.len(), 2);
    assert_eq!(
        (cards[0].name.as_str(), cards[0].driver.as_str()),
        ("Intel UHD Graphics 770", "i915")
    );
    assert_eq!((cards[0].memory, cards[0].busy), (0, None));
    assert_eq!(
        (cards[1].name.as_str(), cards[1].driver.as_str()),
        ("AMD Radeon RX 6700 XT", "amdgpu")
    );
    assert_eq!(
        (cards[1].memory, cards[1].memory_used),
        (12868124672, 1 << 30)
    );
    assert_eq!(
        (cards[1].busy, cards[1].temperature, cards[1].power),
        (Some(12.0), Some(47.0), Some(31.5))
    );

    let sleeping = describe(&amd("sleeping", "suspended\n"));
    assert_eq!(sleeping[0].memory, 12868124672);
    assert_eq!(
        (sleeping[0].busy, sleeping[0].temperature, sleeping[0].power),
        (None, None, None)
    );
}

#[test]
fn nvidia_card_with_and_without_its_library() {
    let files = [
        ("usr/share/misc/pci.ids", IDS),
        ("sys/module/nvidia/version", "590.48.01\n"),
        (
            "proc/driver/nvidia/gpus/0000:01:00.0/information",
            "Model: \t\t NVIDIA GeForce RTX 3060\nIRQ:   \t\t 152\n",
        ),
    ];
    let root = |name: &str, files| {
        FakeRoot::new(name, files).card(NVIDIA_SLOT, "10DE:2504", "nvidia", &[])
    };
    let gpu = &describe(&root("no-nvml", &files))[0];
    assert_eq!(
        (gpu.name.as_str(), gpu.driver.as_str()),
        ("NVIDIA GeForce RTX 3060", "nvidia 590.48.01")
    );
    assert_eq!((gpu.memory, gpu.busy), (0, None));
    // nothing but the list of names
    assert_eq!(
        describe(&root("no-proc", &files[..1]))[0].name,
        "NVIDIA GeForce RTX 3060 Lite Hash Rate"
    );

    let Some(library) = fake("describe", &[]) else {
        return;
    };
    let gpu = &describe(&root("nvml", &[]).with_nvml(&library))[0];
    assert_eq!(
        (gpu.name.as_str(), gpu.driver.as_str()),
        ("NVIDIA GeForce RTX 3060", "nvidia 590.48.01")
    );
    assert_eq!((gpu.memory, gpu.memory_used), (12288 << 20, 1300 << 20));
    assert_eq!(
        (gpu.busy, gpu.temperature, gpu.power),
        (Some(37.0), Some(41.0), Some(16.94))
    );

    // a library that fails to start is as good as none
    let broken = fake("mismatch-describe", &["INIT=18"]).unwrap();
    assert_eq!(
        describe(&root("mismatch", &files).with_nvml(&broken))[0].driver,
        "nvidia 590.48.01"
    );
    let text = report(&root("report", &files).with_nvml(&broken), &[1]);
    assert!(text.contains("library and driver differ"), "{text}");
    for file in [library, broken] {
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn share_of_an_amd_card() {
    let root = amd("share", "active\n");
    // process 10 opened the card twice and gave one of them to 11; 12 is a stranger
    for (pid, fd, id) in [(10, 3, 1), (10, 4, 1), (10, 5, 2), (11, 3, 1), (12, 3, 9)] {
        root.link(&format!("proc/{pid}/fd/{fd}"), "/dev/dri/renderD128");
        root.write(
            &format!("proc/{pid}/fdinfo/{fd}"),
            &client(id, 1024, 1_000_000),
        );
    }
    root.link("proc/10/fd/6", "/dev/null");
    root.write("proc/10/fdinfo/6", &client(3, 1024, 0));
    let mut watch = Watch::new(root.clone());
    let first = watch.read(&[10, 11]);
    assert_eq!(
        first,
        Share {
            memory: Some(2 << 20),
            busy: None
        }
    );

    // asked again at once, it repeats itself
    root.write("proc/10/fdinfo/5", &client(2, 4096, 900_000_000_000));
    assert_eq!(watch.read(&[10, 11]), first);
    watch.asked = Instant::now().checked_sub(Duration::from_secs(10));
    root.write("proc/10/fdinfo/5", &client(2, 4096, 5_001_000_000));
    let share = watch.read(&[10, 11]);
    assert_eq!(share.memory, Some(5 << 20));
    assert!((49.0..51.0).contains(&share.busy.unwrap()), "{share:?}");

    // not even looked at while the card sleeps
    let root = amd("share-sleeping", "suspended\n");
    root.link("proc/10/fd/3", "/dev/dri/renderD128");
    root.write("proc/10/fdinfo/3", &client(1, 1024, 0));
    assert_eq!(Watch::new(root.clone()).read(&[10]), Share::default());
}

#[test]
fn share_of_an_nvidia_card() {
    let Some(library) = fake("share", &[]) else {
        return;
    };
    let me = std::process::id();
    let root = |name: &str, state, control| {
        let more = [("power/runtime_status", state), ("power/control", control)];
        FakeRoot::new(name, &[])
            .card(NVIDIA_SLOT, "10DE:2504", "nvidia", &more)
            .with_nvml(&library)
    };
    let desktop = root("nvidia", "active\n", "on\n");
    let mut watch = Watch::new(desktop.clone());
    assert_eq!(
        watch.read(&[me, 1]),
        Share {
            memory: Some(512 << 20),
            busy: Some(63.0)
        }
    );
    assert_eq!(watch.vain, 0);
    // a process that is not on the card uses nothing of it
    assert_eq!(
        Watch::new(desktop.clone()).read(&[1]),
        Share {
            memory: Some(0),
            busy: Some(0.0)
        }
    );

    let laptop = root("laptop", "suspended\n", "auto\n");
    let mut watch = Watch::new(laptop.clone());
    assert_eq!(watch.read(&[me]), Share::default());
    assert!(watch.nvml.is_none(), "the library would wake the card");
    laptop.write(
        &format!("sys/bus/pci/devices/{NVIDIA_SLOT}/power/runtime_status"),
        "active\n",
    );
    // awake, but not because of us: after some looks, let it go back to sleep
    let mut look = |pids: &[u32], past: Duration| {
        let before = Instant::now().checked_sub(past);
        (watch.asked, watch.nvidia_asked) = (before, before);
        let share = watch.read(pids);
        (watch.nvidia_asked != before).then_some(share.memory)
    };
    for _ in 0..ENOUGH {
        assert_eq!(look(&[1], 2 * PAUSE), Some(Some(0)));
    }
    assert_eq!(look(&[1], 2 * PAUSE), None);
    assert_eq!(look(&[1], 2 * LONG_PAUSE), Some(Some(0)));
    // a new process may need it
    assert_eq!(look(&[1, me], 2 * PAUSE), Some(Some(512 << 20)));
    assert_eq!(look(&[1, me], 2 * PAUSE), Some(Some(512 << 20)));
    // most cards cannot sleep, whatever the system allows
    let power = "Runtime D3 status:          Not supported\nVideo Memory:               Active\n";
    laptop.write(
        &format!("proc/driver/nvidia/gpus/{NVIDIA_SLOT}/power"),
        power,
    );
    assert!(!list(&laptop)[0].may_sleep(&laptop));

    let hidden = fake("share-hidden", &["HIDDEN", "SAMPLES=3"]).unwrap();
    let unknown = root("hidden", "active\n", "on\n").with_nvml(&hidden);
    assert_eq!(Watch::new(unknown.clone()).read(&[me]), Share::default());
    for file in [library, hidden] {
        let _ = std::fs::remove_file(file);
    }
}

/// A sandbox may show the driver but not the PCI bus.
#[test]
fn an_nvidia_card_is_found_without_sys() {
    let about = "proc/driver/nvidia/gpus/0000:01:00.0/information";
    let root = FakeRoot::new(
        "no-sys",
        &[(about, "Model: \t\t NVIDIA GeForce RTX 3060\n")],
    );
    let cards = describe(&root);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].name, "NVIDIA GeForce RTX 3060");
}
