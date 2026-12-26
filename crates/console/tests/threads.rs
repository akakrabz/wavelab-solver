//! Alone in its process, to count threads.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::thread;
use std::time::{Duration, Instant};

use console::{Hub, Table};

#[test]
fn nothing_is_left_behind() {
    let count = |what: &str| fs::read_dir(format!("/proc/self/{what}")).unwrap().count();
    let (threads, files) = (count("task"), count("fd"));
    for _ in 0..20 {
        let hub = Hub::open("Test", Table { commands: &[] }, || {}).unwrap();
        let mut terminal = UnixStream::connect(hub.path()).unwrap();
        assert_eq!(count("task"), threads + 1);
        // Tab has a thread of its own
        terminal
            .write_all(b"{\"complete\":{\"line\":\"s\",\"at\":1}}\n")
            .unwrap();
        let mut answers = BufReader::new(terminal).lines();
        assert!(answers.any(|line| line.unwrap().contains("words")));
        assert_eq!(count("task"), threads + 2);
        hub.push("a line nobody takes");
        hub.close();
        // the kernel lists a thread a moment longer than it can be joined
        let end = Instant::now() + Duration::from_secs(5);
        while count("task") > threads {
            assert!(Instant::now() < end, "a thread stayed");
            thread::sleep(Duration::from_millis(1));
        }
    }
    assert_eq!(count("fd"), files);
}
