//! On-demand public tunnel. Runs `cloudflared` so a player elsewhere can reach
//! a server running on the host's own machine, without port forwarding.

use std::{process::Stdio, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStderr, Command},
    sync::{oneshot, Mutex},
    time::timeout,
};

const START_TIMEOUT: Duration = Duration::from_secs(30);

pub type Shared = Arc<Mutex<Tunnel>>;

pub struct Tunnel {
    program: String,
    child: Option<Child>,
    url: Option<String>,
}

impl Tunnel {
    pub fn new() -> Shared {
        Self::running("cloudflared")
    }

    fn running(program: &str) -> Shared {
        Arc::new(Mutex::new(Tunnel {
            program: program.into(),
            child: None,
            url: None,
        }))
    }

    fn forget_if_exited(&mut self) {
        if self
            .child
            .as_mut()
            .is_some_and(|child| !matches!(child.try_wait(), Ok(None)))
        {
            self.child = None;
            self.url = None;
        }
    }

    /// The public URL, opening cloudflared on the first call. Later calls return
    /// the same tunnel.
    pub async fn start(&mut self, port: u16) -> Result<String, String> {
        if let Some(url) = self.url() {
            return Ok(url);
        }
        let target = format!("http://localhost:{port}");
        let mut child = Command::new(&self.program)
            .args(["tunnel", "--no-autoupdate", "--url", &target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("could not run cloudflared: {e}"))?;
        let stderr = child.stderr.take().expect("stderr is piped");
        let url = timeout(START_TIMEOUT, read_url(stderr))
            .await
            .map_err(|_| "cloudflared did not announce a URL".to_string())?
            .ok_or_else(|| "cloudflared exited without a URL".to_string())?;
        self.child = Some(child);
        self.url = Some(url.clone());
        Ok(url)
    }

    pub fn url(&mut self) -> Option<String> {
        self.forget_if_exited();
        self.url.clone()
    }

    pub async fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }
        self.url = None;
    }
}

/// Watch cloudflared's log for the public URL, then keep draining it so
/// cloudflared never blocks on a full pipe.
async fn read_url(stderr: ChildStderr) -> Option<String> {
    let (tx, rx) = oneshot::channel();
    let mut lines = BufReader::new(stderr).lines();
    tokio::spawn(async move {
        let mut tx = Some(tx);
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = public_url(&line) {
                if let Some(tx) = tx.take() {
                    let _ = tx.send(url);
                }
            }
        }
    });
    rx.await.ok()
}

/// The trycloudflare URL in a cloudflared log line, if it carries one.
fn public_url(line: &str) -> Option<String> {
    let rest = line.get(line.find("https://")?..)?;
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '|')
        .unwrap_or(rest.len());
    rest[..end]
        .contains("trycloudflare.com")
        .then(|| rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_tunnel_that_exits_loses_its_url() {
        let dir = std::env::temp_dir().join(format!("tunneler-tunnel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("cloudflared");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'https://gone.trycloudflare.com' >&2\nsleep 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let tunnel = Tunnel::running(script.to_str().unwrap());
        let mut tunnel = tunnel.lock().await;
        assert!(tunnel.start(0).await.is_ok());
        assert!(tunnel.url().is_some());
        tokio::time::timeout(Duration::from_secs(10), async {
            while tunnel.url().is_some() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the exited tunnel kept its url");
    }

    #[test]
    fn the_url_is_scraped_from_the_banner() {
        let line = "|  https://brave-lion-42.trycloudflare.com                    |";
        assert_eq!(
            public_url(line).as_deref(),
            Some("https://brave-lion-42.trycloudflare.com")
        );
        assert_eq!(public_url("INF Requesting new quick Tunnel"), None);
        assert_eq!(public_url("https://example.com/"), None);
    }
}
