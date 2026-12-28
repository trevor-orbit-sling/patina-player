//! One running Patina per user, for systems without a session bus. A locked file marks the
//! running instance. Commands reach it over a loopback connection whose port and secret are in
//! a file beside the lock, so only programs that can read this user's files can send them.
use crate::{Command, Error, PlayerControl, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const LOCK: &str = "instance.lock";
const ENDPOINT: &str = "instance.endpoint";
const TIMEOUT: Duration = Duration::from_secs(1);
/// How long to wait for a running instance that has not opened its endpoint yet.
const STARTING: Duration = Duration::from_secs(3);

/// Marks this process as the running instance until dropped.
pub(crate) struct Instance {
    _lock: File,
    endpoint: PathBuf,
    address: SocketAddr,
    stop: Arc<AtomicBool>,
}

fn lock(dir: &Path) -> io::Result<Option<File>> {
    // Windows also stops other processes reading a locked file, so it holds no data.
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

impl Instance {
    pub fn claim(dir: &Path, control: Arc<dyn PlayerControl>) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let held = lock(dir)?.ok_or_else(|| Error::new("Patina is already running"))?;
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(Error::new)?;
        let secret: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let endpoint = dir.join(ENDPOINT);
        write_private(&endpoint, &format!("{} {secret}", address.port()))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        thread::Builder::new()
            .name("patina-commands".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopping.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        // A broken or unwelcome client only affects its own connection.
                        let _ = serve(stream, &secret, &*control);
                    }
                }
            })?;
        Ok(Self {
            _lock: held,
            endpoint,
            address,
            stop,
        })
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.address, TIMEOUT);
        let _ = fs::remove_file(&self.endpoint);
    }
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
    // Never reuse an old file: its permissions may differ.
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

fn serve(mut stream: TcpStream, secret: &str, control: &dyn PlayerControl) -> io::Result<()> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    // The longest valid message is the secret, a space and a short command name.
    let mut message = String::new();
    (&mut stream).take(128).read_to_string(&mut message)?;
    let command = message
        .split_once(' ')
        .filter(|(given, _)| *given == secret)
        .and_then(|(_, name)| Command::parse(name));
    let Some(command) = command else {
        return stream.write_all(b"no");
    };
    control.command(command);
    stream.write_all(b"ok")
}

fn send(dir: &Path, command: &str) -> Result<()> {
    let endpoint = fs::read_to_string(dir.join(ENDPOINT))?;
    let (port, secret) = endpoint
        .split_once(' ')
        .and_then(|(port, secret)| Some((port.parse::<u16>().ok()?, secret)))
        .ok_or_else(|| Error::new("The running Patina has no usable endpoint"))?;
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), TIMEOUT)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.write_all(format!("{secret} {command}").as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    stream.take(8).read_to_string(&mut reply)?;
    if reply == "ok" {
        Ok(())
    } else {
        Err(Error::new("The running Patina refused the command"))
    }
}

/// Send a command to the running instance. No running instance is an error.
pub(crate) fn forward(dir: &Path, command: &str) -> Result<()> {
    let command = command.strip_prefix("--").unwrap_or(command);
    if Command::parse(command).is_none() {
        return Err(Error::new("Unknown command"));
    }
    let start = Instant::now();
    loop {
        if !dir.is_dir() || lock(dir)?.is_some() {
            return Err(Error::new("Patina is not running"));
        }
        match send(dir, command) {
            Err(_) if start.elapsed() < STARTING => thread::sleep(Duration::from_millis(50)),
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct Control(mpsc::Sender<Command>);
    impl PlayerControl for Control {
        fn command(&self, command: Command) {
            let _ = self.0.send(command);
        }
    }

    #[test]
    fn commands_reach_the_one_running_instance() {
        let dir = tempfile::tempdir().unwrap();
        assert!(forward(dir.path(), "show").is_err());
        let (tx, rx) = mpsc::channel();
        let control = Arc::new(Control(tx));
        let running = Instance::claim(dir.path(), control.clone()).unwrap();
        assert!(Instance::claim(dir.path(), control.clone()).is_err());
        forward(dir.path(), "--play-pause").unwrap();
        forward(dir.path(), "show").unwrap();
        assert!(forward(dir.path(), "--delete").is_err());
        assert_eq!(rx.recv_timeout(TIMEOUT), Ok(Command::PlayPause));
        assert_eq!(rx.recv_timeout(TIMEOUT), Ok(Command::Show));
        drop(running);
        assert!(forward(dir.path(), "show").is_err());
        Instance::claim(dir.path(), control).unwrap();
    }

    #[test]
    fn a_wrong_secret_or_a_stale_endpoint_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(ENDPOINT), "9 left-by-a-crash").unwrap();
        assert!(forward(dir.path(), "show").is_err());
        let (tx, rx) = mpsc::channel();
        let running = Instance::claim(dir.path(), Arc::new(Control(tx))).unwrap();
        let mut stream = TcpStream::connect(running.address).unwrap();
        stream.write_all(b"guess show").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert_eq!(reply, "no");
        assert!(rx.try_recv().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_endpoint_is_private_to_the_user() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (tx, _rx) = mpsc::channel();
        let _running = Instance::claim(dir.path(), Arc::new(Control(tx))).unwrap();
        let mode = fs::metadata(dir.path().join(ENDPOINT))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
