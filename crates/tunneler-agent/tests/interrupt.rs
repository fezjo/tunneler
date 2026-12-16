#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;
use std::{fs, process};

fn bot(pid_file: &Path) -> String {
    format!(
        "sleep 60 & echo $! > '{}'; while IFS= read -r l; do [ \"$l\" = . ] && printf 'none\\n.\\n'; done",
        pid_file.display()
    )
}

fn read_pid(file: &Path) -> u32 {
    loop {
        if let Some(pid) = fs::read_to_string(file)
            .ok()
            .and_then(|text| text.trim().parse().ok())
        {
            return pid;
        }
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn terminating_the_agent_kills_its_bots() {
    let dir = std::env::temp_dir().join(format!("tunneler-interrupt-{}", process::id()));
    fs::create_dir_all(&dir).unwrap();
    let files = [dir.join("a"), dir.join("b")];
    let mut agent = Command::new(env!("CARGO_BIN_EXE_tunneler-proboj"))
        .args(["--spawn", "--seed", "1"])
        .arg("--player")
        .arg(format!("a={}", bot(&files[0])))
        .arg("--player")
        .arg(format!("b={}", bot(&files[1])))
        .spawn()
        .unwrap();
    let pids = files.map(|file| read_pid(&file));
    Command::new("kill")
        .arg(agent.id().to_string())
        .status()
        .unwrap();
    agent.wait().unwrap();
    let gone = (0..100).any(|_| {
        sleep(Duration::from_millis(20));
        pids.iter()
            .all(|pid| !Path::new(&format!("/proc/{pid}")).exists())
    });
    fs::remove_dir_all(dir).unwrap();
    assert!(gone, "a bot outlived the agent");
}
