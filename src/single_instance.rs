use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::thread;
use std::time::Duration;

const ACTIVATION_ADDR: &str = "127.0.0.1:47813";
const ACTIVATION_TOKEN: &[u8] = b"vrchat-fast-heart:activate\n";
const ACTIVATION_ACK: &[u8] = b"ok\n";

pub enum InstanceStatus {
    Primary(PrimaryInstance),
    Existing,
}

pub struct PrimaryInstance {
    activation_rx: Option<mpsc::Receiver<()>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl PrimaryInstance {
    pub fn take_activation_rx(&mut self) -> mpsc::Receiver<()> {
        self.activation_rx
            .take()
            .expect("activation receiver can only be taken once")
    }
}

impl Drop for PrimaryInstance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(ACTIVATION_ADDR);

        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub fn acquire() -> std::io::Result<InstanceStatus> {
    match TcpListener::bind(ACTIVATION_ADDR) {
        Ok(listener) => {
            listener.set_nonblocking(true)?;
            let (activation_tx, activation_rx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let handle = spawn_activation_listener(listener, Arc::clone(&stop), activation_tx);

            Ok(InstanceStatus::Primary(PrimaryInstance {
                activation_rx: Some(activation_rx),
                stop,
                handle: Some(handle),
            }))
        }
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            request_activation()?;
            Ok(InstanceStatus::Existing)
        }
        Err(error) => Err(error),
    }
}

fn spawn_activation_listener(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    activation_tx: mpsc::Sender<()>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => handle_activation_stream(stream, &activation_tx),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(100));
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
    })
}

fn handle_activation_stream(mut stream: TcpStream, activation_tx: &mpsc::Sender<()>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let mut buffer = vec![0; ACTIVATION_TOKEN.len()];
    if stream.read_exact(&mut buffer).is_ok() && buffer == ACTIVATION_TOKEN {
        let _ = stream.write_all(ACTIVATION_ACK);
        let _ = activation_tx.send(());
    }
}

fn request_activation() -> std::io::Result<()> {
    let addr: SocketAddr = ACTIVATION_ADDR.parse().expect("valid activation address");
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(ACTIVATION_TOKEN)?;

    let mut ack = vec![0; ACTIVATION_ACK.len()];
    stream.read_exact(&mut ack)?;
    if ack == ACTIVATION_ACK {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "activation listener returned an invalid response",
        ))
    }
}
