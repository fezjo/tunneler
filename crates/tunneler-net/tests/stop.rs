//! The server binary stopped with SIGTERM takes its tunnel's cloudflared with it.
#![cfg(target_os = "linux")]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        sleep(Duration::from_millis(20));
    }
}

fn post_tunnel(port: u16) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(b"POST /tunnel HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    reply
}

fn alive(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| stat.split_whitespace().nth(2) != Some("Z"))
}

fn exited(server: &mut Child) -> bool {
    server.try_wait().unwrap().is_some()
}

#[test]
fn sigterm_stops_the_tunnel_child() {
    let dir = std::env::temp_dir().join(format!("tunneler-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pid_file = dir.join("cloudflared.pid");
    let script = dir.join("cloudflared");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho $$ > {}\necho 'https://fake.trycloudflare.com' >&2\nexec sleep 600\n",
            pid_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let path = format!(
        "{}:{}",
        dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut server = Command::new(env!("CARGO_BIN_EXE_tunneler-net"))
        .env("TUNNELER_ADDR", format!("127.0.0.1:{port}"))
        .env("TUNNELER_WEB", "/nonexistent")
        .env("TUNNELER_RECORDINGS", dir.join("recordings"))
        .env("TUNNELER_STUN", "")
        .env("PATH", path)
        .spawn()
        .unwrap();
    wait_until("the server never listened", || {
        TcpStream::connect(("127.0.0.1", port)).is_ok()
    });

    assert!(post_tunnel(port).contains("fake.trycloudflare.com"));
    let cloudflared = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_string();
    assert!(alive(&cloudflared));

    Command::new("kill")
        .args(["-TERM", &server.id().to_string()])
        .status()
        .unwrap();
    wait_until("the server ignored SIGTERM", || exited(&mut server));
    wait_until("cloudflared outlived the server", || !alive(&cloudflared));
    let _ = std::fs::remove_dir_all(&dir);
}
