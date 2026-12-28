// SPDX-License-Identifier: GPL-3.0-only

//! Local single-user IPC between a running LumaLink GUI/tray instance and
//! `lumalink ctl` invocations. Uses a Unix domain socket (`0600`) on Linux
//! and a local Named Pipe on Windows, with zero extra dependencies.

use serde::{Deserialize, Serialize};
use std::{io, sync::Arc};
use tokio::{
    sync::oneshot,
    time::{Duration, timeout},
};

pub const MAX_FRAME_BYTES: usize = 16 * 1024;
const SERVER_READ_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(unix)]
const CLIENT_CONNECT_TIMEOUT: Duration = Duration::from_millis(150);
const CLIENT_REPLY_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum IpcTarget {
    Device(String),
    Group(String),
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    Status,
    ShowWindow,
    Scene {
        name: String,
    },
    Power {
        on: bool,
        target: IpcTarget,
    },
    Toggle {
        default_on: bool,
        target: IpcTarget,
    },
    Rgb {
        r: u8,
        g: u8,
        b: u8,
        #[serde(default)]
        brightness: Option<u8>,
        target: IpcTarget,
    },
    Brightness {
        level: u8,
        target: IpcTarget,
    },
    White {
        level: u8,
        target: IpcTarget,
    },
    Ct {
        warm: u8,
        target: IpcTarget,
    },
    Effect {
        id: u16,
        #[serde(default)]
        speed: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        brightness: Option<u8>,
        #[serde(default)]
        scene: bool,
        target: IpcTarget,
    },
    Sleep {
        minutes: Option<u64>,
    },
    QueryState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<serde_json::Value>,
    },
    Error {
        message: String,
    },
}

impl IpcResponse {
    pub fn ok(message: impl Into<String>, data: Option<serde_json::Value>) -> Self {
        Self::Ok {
            message: message.into(),
            data,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self::Error {
            message: message.into(),
        }
    }
}

pub type Handler = Arc<dyn Fn(IpcRequest, oneshot::Sender<IpcResponse>) + Send + Sync + 'static>;

pub struct ServerHandle {
    stop: Option<oneshot::Sender<()>>,
    #[cfg(unix)]
    socket_path: Option<std::path::PathBuf>,
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        #[cfg(unix)]
        if let Some(path) = self.socket_path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Start the IPC server on the default per-user endpoint inside the given Tokio runtime.
pub fn spawn_server(handle: &tokio::runtime::Handle, handler: Handler) -> io::Result<ServerHandle> {
    #[cfg(unix)]
    {
        let path = default_socket_path()?;
        spawn_server_at(handle, path, handler)
    }
    #[cfg(windows)]
    {
        let name = default_pipe_name();
        spawn_server_pipe(handle, name, handler)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (handle, handler);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "IPC is not supported on this platform",
        ))
    }
}

/// Try sending a request to a running local LumaLink GUI/tray instance.
/// Returns `None` if no instance is listening, or `Some(Result)` if an instance responded.
pub fn try_send(req: &IpcRequest) -> Option<Result<IpcResponse, String>> {
    #[cfg(unix)]
    {
        let path = default_socket_path().ok()?;
        try_send_at(&path, req)
    }
    #[cfg(windows)]
    {
        let name = default_pipe_name();
        try_send_pipe(&name, req)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = req;
        None
    }
}

fn encode_line<T: Serialize>(value: &T) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    if bytes.len() + 1 > MAX_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "IPC frame exceeds maximum size",
        ));
    }
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(unix)]
pub fn default_socket_path() -> io::Result<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let p = std::path::PathBuf::from(dir);
        if p.is_absolute() {
            return Ok(p.join("lumalink.sock"));
        }
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "user".into());
    let safe: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    Ok(std::env::temp_dir().join(format!("lumalink-{safe}.sock")))
}

#[cfg(unix)]
async fn read_line_unix(stream: &tokio::net::UnixStream) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 1024];
    loop {
        stream.readable().await?;
        match stream.try_read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(pos) = chunk[..n].iter().position(|&b| b == b'\n') {
                    if buf.len() + pos > MAX_FRAME_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "IPC frame too large",
                        ));
                    }
                    buf.extend_from_slice(&chunk[..pos]);
                    return Ok(buf);
                }
                if buf.len() + n > MAX_FRAME_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "IPC frame too large",
                    ));
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(buf)
}

#[cfg(unix)]
async fn write_all_unix(stream: &tokio::net::UnixStream, data: &[u8]) -> io::Result<()> {
    let mut off = 0;
    while off < data.len() {
        stream.writable().await?;
        match stream.try_write(&data[off..]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "IPC peer closed before write completed",
                ));
            }
            Ok(n) => off += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(unix)]
pub fn spawn_server_at(
    handle: &tokio::runtime::Handle,
    path: std::path::PathBuf,
    handler: Handler,
) -> io::Result<ServerHandle> {
    use std::os::unix::fs::PermissionsExt;
    if path.exists() {
        // Only remove a stale socket file if nothing is actively listening.
        if std::os::unix::net::UnixStream::connect(&path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "Another LumaLink IPC server is already listening",
            ));
        }
        let _ = std::fs::remove_file(&path);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let listener = {
        let _guard = handle.enter();
        tokio::net::UnixListener::bind(&path)?
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    handle.spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = &mut stop_rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { continue };
                    let handler = handler.clone();
                    tokio::spawn(async move {
                        let resp = match timeout(SERVER_READ_TIMEOUT, read_line_unix(&stream)).await {
                            Ok(Ok(line)) if !line.is_empty() => {
                                match serde_json::from_slice::<IpcRequest>(&line) {
                                    Ok(req) => {
                                        let (tx, rx) = oneshot::channel();
                                        handler(req, tx);
                                        match timeout(CLIENT_REPLY_TIMEOUT, rx).await {
                                            Ok(Ok(r)) => r,
                                            Ok(Err(_)) => IpcResponse::err("LumaLink closed before replying."),
                                            Err(_) => IpcResponse::err("IPC command timed out."),
                                        }
                                    }
                                    Err(e) => IpcResponse::err(format!("Invalid IPC request: {e}")),
                                }
                            }
                            Ok(Ok(_)) => IpcResponse::err("Empty IPC request."),
                            Ok(Err(e)) => IpcResponse::err(format!("IPC read error: {e}")),
                            Err(_) => IpcResponse::err("IPC read timed out."),
                        };
                        if let Ok(bytes) = encode_line(&resp) {
                            let _ = timeout(Duration::from_secs(2), write_all_unix(&stream, &bytes)).await;
                        }
                    });
                }
            }
        }
    });
    Ok(ServerHandle {
        stop: Some(stop_tx),
        socket_path: Some(path),
    })
}

#[cfg(unix)]
pub fn try_send_at(
    path: &std::path::Path,
    req: &IpcRequest,
) -> Option<Result<IpcResponse, String>> {
    use std::io::{BufRead, BufReader, Write};
    let mut stream = match std::os::unix::net::UnixStream::connect(path) {
        Ok(s) => s,
        Err(_) => return None,
    };
    let _ = stream.set_write_timeout(Some(CLIENT_CONNECT_TIMEOUT));
    let _ = stream.set_read_timeout(Some(CLIENT_REPLY_TIMEOUT));
    let payload = match encode_line(req) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.to_string())),
    };
    if let Err(e) = stream.write_all(&payload) {
        return Some(Err(format!("IPC write failed: {e}")));
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    match reader.read_line(&mut line) {
        Ok(0) => Some(Err("IPC server closed without response.".into())),
        Ok(_) => match serde_json::from_str::<IpcResponse>(line.trim()) {
            Ok(resp) => Some(Ok(resp)),
            Err(e) => Some(Err(format!("Invalid IPC response: {e}"))),
        },
        Err(e) => Some(Err(format!("IPC read failed: {e}"))),
    }
}

#[cfg(windows)]
fn default_pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
    let safe: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    format!(r"\\.\pipe\lumalink-{safe}")
}

#[cfg(windows)]
async fn read_line_pipe(
    pipe: &tokio::net::windows::named_pipe::NamedPipeServer,
) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 1024];
    loop {
        pipe.readable().await?;
        match pipe.try_read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(pos) = chunk[..n].iter().position(|&b| b == b'\n') {
                    if buf.len() + pos > MAX_FRAME_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "IPC frame too large",
                        ));
                    }
                    buf.extend_from_slice(&chunk[..pos]);
                    return Ok(buf);
                }
                if buf.len() + n > MAX_FRAME_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "IPC frame too large",
                    ));
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(buf)
}

#[cfg(windows)]
async fn write_all_pipe(
    pipe: &tokio::net::windows::named_pipe::NamedPipeServer,
    data: &[u8],
) -> io::Result<()> {
    let mut off = 0;
    while off < data.len() {
        pipe.writable().await?;
        match pipe.try_write(&data[off..]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "IPC peer closed before write completed",
                ));
            }
            Ok(n) => off += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn spawn_server_pipe(
    handle: &tokio::runtime::Handle,
    name: String,
    handler: Handler,
) -> io::Result<ServerHandle> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let first = {
        let _guard = handle.enter();
        ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&name)?
    };
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    handle.spawn(async move {
        let mut server = first;
        loop {
            tokio::select! {
                biased;
                _ = &mut stop_rx => break,
                res = server.connect() => {
                    if res.is_err() {
                        break;
                    }
                    let connected = server;
                    match ServerOptions::new()
                        .reject_remote_clients(true)
                        .create(&name)
                    {
                        Ok(next) => server = next,
                        Err(_) => break,
                    }
                    let handler = handler.clone();
                    tokio::spawn(async move {
                        let resp = match timeout(SERVER_READ_TIMEOUT, read_line_pipe(&connected)).await {
                            Ok(Ok(line)) if !line.is_empty() => {
                                match serde_json::from_slice::<IpcRequest>(&line) {
                                    Ok(req) => {
                                        let (tx, rx) = oneshot::channel();
                                        handler(req, tx);
                                        match timeout(CLIENT_REPLY_TIMEOUT, rx).await {
                                            Ok(Ok(r)) => r,
                                            Ok(Err(_)) => IpcResponse::err("LumaLink closed before replying."),
                                            Err(_) => IpcResponse::err("IPC command timed out."),
                                        }
                                    }
                                    Err(e) => IpcResponse::err(format!("Invalid IPC request: {e}")),
                                }
                            }
                            Ok(Ok(_)) => IpcResponse::err("Empty IPC request."),
                            Ok(Err(e)) => IpcResponse::err(format!("IPC read error: {e}")),
                            Err(_) => IpcResponse::err("IPC read timed out."),
                        };
                        if let Ok(bytes) = encode_line(&resp) {
                            let _ = timeout(Duration::from_secs(2), write_all_pipe(&connected, &bytes)).await;
                        }
                    });
                }
            }
        }
    });
    Ok(ServerHandle {
        stop: Some(stop_tx),
    })
}

#[cfg(windows)]
fn try_send_pipe(name: &str, req: &IpcRequest) -> Option<Result<IpcResponse, String>> {
    use std::fs::OpenOptions;
    use std::io::{BufRead, BufReader, Write};
    let mut file = match OpenOptions::new().read(true).write(true).open(name) {
        Ok(f) => f,
        Err(_) => return None,
    };
    let payload = match encode_line(req) {
        Ok(b) => b,
        Err(e) => return Some(Err(e.to_string())),
    };
    if let Err(e) = file.write_all(&payload) {
        return Some(Err(format!("IPC write failed: {e}")));
    }
    let _ = file.flush();
    let mut line = String::new();
    let mut reader = BufReader::new(file);
    match reader.read_line(&mut line) {
        Ok(0) => Some(Err("IPC server closed without response.".into())),
        Ok(_) => match serde_json::from_str::<IpcResponse>(line.trim()) {
            Ok(resp) => Some(Ok(resp)),
            Err(e) => Some(Err(format!("Invalid IPC response: {e}"))),
        },
        Err(e) => Some(Err(format!("IPC read failed: {e}"))),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn unix_ipc_roundtrip_stale_recovery_and_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("test.sock");
        // No server listening -> None fallback.
        assert!(try_send_at(&sock, &IpcRequest::Ping).is_none());

        // Stale regular file is replaced cleanly when server binds.
        std::fs::write(&sock, b"stale").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let handler: Handler = Arc::new(|req, reply| {
            let resp = match req {
                IpcRequest::Ping => IpcResponse::ok("pong", None),
                IpcRequest::Status => {
                    IpcResponse::ok("idle", Some(serde_json::json!({ "state": "idle" })))
                }
                IpcRequest::ShowWindow => IpcResponse::ok("shown", None),
                _ => IpcResponse::err("unsupported"),
            };
            let _ = reply.send(resp);
        });
        let server = spawn_server_at(rt.handle(), sock.clone(), handler).unwrap();
        let sock_client = sock.clone();
        let client = std::thread::spawn(move || {
            let r1 = try_send_at(&sock_client, &IpcRequest::Ping)
                .unwrap()
                .unwrap();
            assert_eq!(r1, IpcResponse::ok("pong", None));
            let r2 = try_send_at(&sock_client, &IpcRequest::Status)
                .unwrap()
                .unwrap();
            assert!(matches!(r2, IpcResponse::Ok { data: Some(_), .. }));
            let r3 = try_send_at(&sock_client, &IpcRequest::ShowWindow)
                .unwrap()
                .unwrap();
            assert_eq!(r3, IpcResponse::ok("shown", None));
        });
        rt.block_on(async {
            while !client.is_finished() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        client.join().unwrap();
        drop(server);
        assert!(!sock.exists());
    }
}
