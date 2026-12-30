//! The supervisor owns the child handles. EOF on its private pipe also covers a UI crash.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub const URL: &str = "http://127.0.0.1:18787/";
const KANZO_CONFIG: &str = "listen = \"127.0.0.1\"\nport = 18784\nmcp_http = false\n";

pub fn data() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("Нет домашней папки")?
        .join("Library/Application Support/Zakaz SPB"))
}
pub fn binary(name: &str) -> Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(name))
}

pub static SUPERVISOR: std::sync::Mutex<Option<Supervisor>> = std::sync::Mutex::new(None);
pub struct Supervisor(Child);
impl Supervisor {
    pub fn start() -> Result<Self> {
        let mut child = Command::new(env::current_exe()?)
            .arg("--services")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
        if line.trim() != "READY" {
            let _ = child.wait();
            bail!("Не удалось запустить службы. {}", line.trim());
        }
        Ok(Self(child))
    }
}
impl Drop for Supervisor {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

struct Group {
    children: Vec<Child>,
    _lock: File,
    token: PathBuf,
}
impl Drop for Group {
    fn drop(&mut self) {
        for child in self.children.iter_mut().rev() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.token);
    }
}

fn ready(port: u16, path: &str) -> io::Result<bool> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(Duration::from_millis(400)))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )?;
    let mut status = String::new();
    BufReader::new(stream).read_line(&mut status)?;
    Ok(status.starts_with("HTTP/1.1 200"))
}

fn boot() -> Result<Group> {
    let dir = data()?;
    fs::create_dir_all(dir.join("kanzo"))?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("app.lock"))?;
    lock.try_lock().context("Zakaz SPB уже работает")?;
    let mut group = Group {
        children: Vec::new(),
        _lock: lock,
        token: dir.join("access"),
    };
    let specs = [
        ("zakupki-store", 18781, "/health"),
        ("zakupki-registry", 18780, "/health"),
        ("kanzo", 18784, "/api/board"),
        ("zakupki-mcp", 18787, "/"),
    ];
    for (_, port, _) in specs {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .with_context(|| format!("Локальный порт {port} занят"))?;
    }
    let config = dir.join("kanzo/config.toml");
    if !config.exists() {
        fs::write(&config, KANZO_CONFIG)?;
    }
    ensure!(
        fs::read_to_string(&config)? == KANZO_CONFIG,
        "Изменён локальный config.toml Kanzo. Проверьте настройки сети."
    );
    let mut bytes = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut token = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&group.token)?;
    for byte in bytes {
        write!(token, "{byte:02x}")?;
    }
    drop(token);
    let log = File::create(dir.join("startup.log"))?;
    for (name, port, path) in specs {
        let mut cmd = Command::new(binary(name)?);
        cmd.current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log.try_clone()?);
        if name == "kanzo" {
            cmd.arg("--home")
                .arg(dir.join("kanzo"))
                .arg("--no-open")
                .args(["--port", "18784"]);
        }
        group.children.push(
            cmd.spawn()
                .with_context(|| format!("Не удалось открыть {name}"))?,
        );
        let start = Instant::now();
        loop {
            let child = group.children.last_mut().unwrap();
            if let Some(status) = child.try_wait()? {
                bail!("{name} завершился ({status}). Подробности в startup.log");
            }
            if ready(port, path).unwrap_or(false) {
                break;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(12),
                "{name} не отвечает. Подробности в startup.log"
            );
            thread::sleep(Duration::from_millis(55));
        }
    }
    Ok(group)
}

pub fn supervise() {
    match boot() {
        Ok(_group) => {
            println!("READY");
            let _ = io::stdin().read_exact(&mut [0]);
        }
        Err(e) => println!("{e:#}"),
    }
}
