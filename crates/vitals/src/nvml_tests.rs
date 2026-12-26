use super::*;
use std::path::PathBuf;
use std::process::Command;

const MB: u64 = 1 << 20;
const SLOT: &str = "0000:01:00.0";

/// Builds the stand-in of `tests/fake_nvml.c`; none without a C compiler.
pub fn fake(name: &str, options: &[&str]) -> Option<PathBuf> {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_nvml.c");
    let library = std::env::temp_dir().join(format!("vitals-{}-{name}.so", std::process::id()));
    let mut cc = Command::new("cc");
    cc.args(["-shared", "-fPIC", "-w", "-o"])
        .arg(&library)
        .arg(source);
    cc.args(options.iter().map(|option| format!("-D{option}")));
    match cc.status() {
        Ok(status) => assert!(status.success(), "the stand-in does not compile"),
        Err(_) => {
            println!("skipped: no C compiler");
            return None;
        }
    }
    Some(library)
}

fn open(name: &str, options: &[&str]) -> Option<Result<Nvml, Problem>> {
    let library = fake(name, options)?;
    let nvml = Nvml::open(library.as_os_str());
    let _ = std::fs::remove_file(library);
    Some(nvml)
}

/// What the stand-in says about this process and the first stranger.
fn ours(nvml: &Nvml) -> Result<[Option<Option<u64>>; 2], Problem> {
    let found = nvml.processes(nvml.device(SLOT)?)?;
    Ok([std::process::id(), 4_000_001].map(|pid| found.get(&pid).copied()))
}

#[test]
fn layouts_are_those_of_the_header() {
    use std::mem::offset_of;
    // printed by a C program that includes nvml.h
    assert_eq!((size_of::<Memory>(), offset_of!(Memory, used)), (24, 16));
    assert_eq!(
        (
            size_of::<MemoryV2>(),
            offset_of!(MemoryV2, total),
            offset_of!(MemoryV2, used)
        ),
        (40, 8, 32)
    );
    assert_eq!(size_of::<Utilization>(), 8);
    assert_eq!(
        (size_of::<ProcessV1>(), offset_of!(ProcessV1, memory)),
        (16, 8)
    );
    assert_eq!(
        (
            size_of::<Process>(),
            offset_of!(Process, memory),
            offset_of!(Process, gpu_instance)
        ),
        (24, 8, 16)
    );
    assert_eq!(
        (
            size_of::<Sample>(),
            offset_of!(Sample, time),
            offset_of!(Sample, sm)
        ),
        (32, 8, 16)
    );
}

#[test]
fn a_card_tells_everything() {
    let Some(nvml) = open("all", &[]) else { return };
    let nvml = nvml.unwrap();
    let card = nvml.device(SLOT).unwrap();
    assert_eq!(nvml.driver().unwrap(), "590.48.01");
    assert_eq!(nvml.name(card).unwrap(), "NVIDIA GeForce RTX 3060");
    // 300 MB are the driver's own and not free either, although `used` leaves them out
    assert_eq!(nvml.memory(card), Ok((12288 * MB, 1300 * MB)));
    assert_eq!(
        (nvml.busy(card), nvml.temperature(card), nvml.power(card)),
        (Ok(37.0), Ok(41.0), Ok(16.94))
    );
    // in both lists, counted once
    assert_eq!(
        ours(&nvml),
        Ok([Some(Some(512 * MB)), Some(Some(100 * MB))])
    );
    let busy = nvml.busy_processes(card, 1_000_000).unwrap();
    assert_eq!(
        busy,
        HashMap::from([(std::process::id(), 63.0), (4_000_001, 30.0)])
    );
    assert_eq!(nvml.device("0000:02:00.0"), Err(Problem::Code(NOT_FOUND)));
    assert!(nvml.device("nonsense").is_err() && nvml.device("a\0b").is_err());
}

#[test]
fn older_libraries_and_drivers() {
    let versions: [(&str, &[&str]); 4] = [
        ("v2", &["NO_V3"]),
        ("v1", &["NO_V3", "NO_V2", "NO_MEMORY_V2"]),
        ("mixed", &["OLD_DRIVER"]),
        ("mixed-v1", &["OLD_DRIVER", "NO_V2"]),
    ];
    for (name, options) in versions {
        let Some(nvml) = open(name, options) else {
            return;
        };
        let nvml = nvml.unwrap();
        assert_eq!(
            ours(&nvml),
            Ok([Some(Some(512 * MB)), Some(Some(100 * MB))]),
            "{name}"
        );
        assert_eq!(
            nvml.memory(nvml.device(SLOT).unwrap()),
            Ok((12288 * MB, 1300 * MB))
        );
    }
}

#[test]
fn many_processes_and_odd_entries() {
    let Some(nvml) = open("many", &["MANY=500"]) else {
        return;
    };
    let nvml = nvml.unwrap();
    assert_eq!(
        nvml.processes(nvml.device(SLOT).unwrap()).unwrap().len(),
        500
    );
    // entries longer than the header says must not be written past the end
    let nvml = open("long", &["LONG_ENTRIES", "MANY=32"]).unwrap().unwrap();
    assert_eq!(ours(&nvml).unwrap()[0], Some(Some(512 * MB)));
    let nvml = open("hidden", &["HIDDEN"]).unwrap().unwrap();
    assert_eq!(ours(&nvml).unwrap()[0], Some(None));
}

#[test]
fn failures_are_told_apart() {
    assert_eq!(
        Nvml::open("libnvidia-ml-is-not-here.so.1".as_ref()).err(),
        Some(Problem::NoLibrary)
    );
    // any other library lacks the functions
    assert_eq!(
        Nvml::open("libc.so.6".as_ref()).err(),
        Some(Problem::NoFunction)
    );
    let Some(mismatch) = open("mismatch", &["INIT=18"]) else {
        return;
    };
    assert_eq!(mismatch.err(), Some(Problem::Code(18)));
    let nvml = open("forbidden", &["LISTS=4", "SAMPLES=3"])
        .unwrap()
        .unwrap();
    let card = nvml.device(SLOT).unwrap();
    assert_eq!(nvml.processes(card), Err(Problem::Code(4)));
    assert_eq!(nvml.busy_processes(card, 0), Err(Problem::Code(3)));
    let nvml = open("idle", &["SAMPLES=6"]).unwrap().unwrap();
    assert_eq!(
        nvml.busy_processes(nvml.device(SLOT).unwrap(), 0),
        Ok(HashMap::new())
    );
}
