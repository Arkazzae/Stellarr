struct Server {
    dir: PathBuf,
    child: Option<Child>,
    origin: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn server() -> (Server, String) {
    server_with(&[])
}
fn server_with(settings: &[(&str, &str)]) -> (Server, String) {
    server_at(settings, "127.0.0.1:0")
}
fn server_at(settings: &[(&str, &str)], listen: &str) -> (Server, String) {
    let dir = std::env::temp_dir().join(format!("stellarr-api-test-{}", new_message_id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    }
    #[cfg(not(unix))]
    fs::create_dir(&dir).unwrap();
    let mut server = Server {
        dir,
        child: None,
        origin: String::new(),
    };
    let code = launch(&mut server, settings, listen, true);
    (server, code)
}
fn launch(server: &mut Server, settings: &[(&str, &str)], listen: &str, initial: bool) -> String {
    assert!(server.child.is_none());
    server.origin.clear();
    let bin = std::env::var_os("STELLARR_API_BIN")
        .expect("set STELLARR_API_BIN to the local API executable");
    let child = server.child.insert(
        std::process::Command::new(bin)
            .env_clear()
            .envs(settings.iter().copied())
            .env("STELLARR_ENVIRONMENT", "Testing")
            .env("STELLARR_API_LISTEN", listen)
            .env("STELLARR_DATA_ROOT", &server.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains("Setup code: ") || line.contains("Now listening on: http://") {
                let _ = tx.send(line);
            }
        }
    });
    let mut code = String::new();
    while server.origin.is_empty() || (initial && code.is_empty()) {
        let line = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("local API did not start");
        if let Some((_, addr)) = line.split_once("Now listening on: http://") {
            let addr: SocketAddr = addr.trim().parse().unwrap();
            assert!(addr.ip().is_loopback());
            server.origin = format!("http://{addr}");
        }
        if let Some((_, value)) = line.split_once("Setup code: ") {
            code = value.split('.').next().unwrap().into();
        }
    }
    code
}
