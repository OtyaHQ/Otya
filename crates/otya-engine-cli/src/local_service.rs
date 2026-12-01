#![cfg(target_os = "linux")]

use std::{
    fs::{self, Metadata, Permissions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

use otya_engine_core::{discover_engine_paths_for, prepare_engine_directories};
use serde::{Deserialize, Serialize};

const PROTOCOL_VERSION: u16 = 1;
const MAX_REQUEST_BYTES: usize = 4096;
const MAX_RESPONSE_BYTES: usize = 4096;
const IO_TIMEOUT: Duration = Duration::from_secs(5);
const SOCKET_FILE_NAME: &str = "control.sock";

#[derive(Debug, Clone, Serialize)]
pub struct ServiceStatus {
    pub running: bool,
    pub socket: PathBuf,
    pub protocol_version: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    protocol: u16,
    id: String,
    method: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Response {
    protocol: u16,
    id: Option<String>,
    ok: bool,
    result: Option<serde_json::Value>,
    error: Option<String>,
}

#[derive(Debug)]
struct SocketIdentity {
    path: PathBuf,
    device: u64,
    inode: u64,
    owner_uid: u32,
}

impl Drop for SocketIdentity {
    fn drop(&mut self) {
        // Remove only the exact socket inode created by this process. If another
        // same-user process replaced the path, do not unlink its replacement.
        if let Ok(metadata) = fs::symlink_metadata(&self.path) {
            if is_same_socket(&metadata, self) {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

/// Run the local foreground operator service. It never opens a TCP/HTTP listener.
pub fn run(instance: Option<&str>) -> Result<(), String> {
    let socket = socket_path(instance)?;
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;

    // This is the explicit service-start action. The existing Linux secure
    // directory walker uses O_NOFOLLOW, owner checks and mode 0700.
    prepare_engine_directories(&paths).map_err(|error| error.to_string())?;

    let runtime_dir = paths
        .runtime_dir
        .as_ref()
        .ok_or_else(|| {
            "XDG_RUNTIME_DIR is unavailable; the local service will not start without a private runtime directory".to_owned()
        })?;

    validate_socket_path(&socket)?;
    let parent_metadata = fs::metadata(runtime_dir)
        .map_err(|error| format!("cannot inspect private runtime directory: {error}"))?;
    if !parent_metadata.is_dir() || parent_metadata.mode() & 0o7777 != 0o700 {
        return Err("runtime directory is not a private owner-only directory".to_owned());
    }

    remove_stale_socket(&socket, &parent_metadata)?;

    let listener = UnixListener::bind(&socket)
        .map_err(|error| format!("could not bind the local operator socket: {error}"))?;
    if let Err(error) = fs::set_permissions(&socket, Permissions::from_mode(0o600)) {
        let _ = fs::remove_file(&socket);
        return Err(format!(
            "could not restrict operator socket permissions: {error}"
        ));
    }

    let metadata = fs::symlink_metadata(&socket)
        .map_err(|error| format!("could not inspect newly created socket: {error}"))?;
    if !metadata.file_type().is_socket() || metadata.uid() != parent_metadata.uid() {
        let _ = fs::remove_file(&socket);
        return Err("new operator socket failed its ownership/type check".to_owned());
    }
    if metadata.mode() & 0o7777 != 0o600 {
        let _ = fs::remove_file(&socket);
        return Err("new operator socket does not have owner-only permissions".to_owned());
    }

    let _identity = SocketIdentity {
        path: socket,
        device: metadata.dev(),
        inode: metadata.ino(),
        owner_uid: metadata.uid(),
    };

    loop {
        match listener.accept() {
            Ok((stream, _address)) => {
                // A malformed or timed-out client must not stop the service.
                let _ = serve_connection(stream);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(format!("local operator socket accept failed: {error}"));
            }
        }
    }
}

/// Check the socket with a versioned, read-only ping. Does not create directories.
pub fn status(instance: Option<&str>) -> Result<ServiceStatus, String> {
    let socket = socket_path(instance)?;
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let runtime_dir = paths
        .runtime_dir
        .as_ref()
        .ok_or_else(|| "XDG_RUNTIME_DIR is unavailable".to_owned())?;

    validate_socket_path(&socket)?;

    let parent_metadata = match fs::symlink_metadata(runtime_dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ServiceStatus {
                running: false,
                socket,
                protocol_version: PROTOCOL_VERSION,
            });
        }
        Err(error) => return Err(format!("could not inspect runtime directory: {error}")),
    };

    if !parent_metadata.is_dir() || parent_metadata.mode() & 0o7777 != 0o700 {
        return Err("runtime directory is not a private owner-only directory".to_owned());
    }

    let socket_metadata = match fs::symlink_metadata(&socket) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(ServiceStatus {
                running: false,
                socket,
                protocol_version: PROTOCOL_VERSION,
            });
        }
        Err(error) => return Err(format!("could not inspect operator socket: {error}")),
    };

    if !socket_metadata.file_type().is_socket()
        || socket_metadata.uid() != parent_metadata.uid()
    {
        return Err(
            "operator socket path is not a socket owned by this runtime directory owner".to_owned(),
        );
    }
    if socket_metadata.mode() & 0o7777 != 0o600 {
        return Err("operator socket permissions are not owner-only".to_owned());
    }

    match exchange(&socket, "status-check", "ping") {
        Ok(response) if response.ok => Ok(ServiceStatus {
            running: true,
            socket,
            protocol_version: response.protocol,
        }),
        Ok(_) => Err(
            "operator socket responded but did not accept the protocol v1 ping; it may be an incompatible service".to_owned(),
        ),
        Err(error) if is_stale_socket_error(&error) => Ok(ServiceStatus {
            running: false,
            socket,
            protocol_version: PROTOCOL_VERSION,
        }),
        Err(error) => Err(error),
    }
}

fn socket_path(instance: Option<&str>) -> Result<PathBuf, String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let runtime = paths
        .runtime_dir
        .ok_or_else(|| {
            "XDG_RUNTIME_DIR is unavailable; local operator service mode requires a private runtime directory".to_owned()
        })?;
    Ok(runtime.join(SOCKET_FILE_NAME))
}

fn validate_socket_path(path: &Path) -> Result<(), String> {
    use std::os::unix::ffi::OsStrExt;

    // Linux sockaddr_un.sun_path is 108 bytes including its terminating NUL.
    if path.as_os_str().as_bytes().len() > 107 {
        return Err(
            "operator socket path exceeds the Linux Unix-domain socket path limit".to_owned(),
        );
    }
    Ok(())
}

fn remove_stale_socket(path: &Path, parent_metadata: &Metadata) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "could not inspect existing operator socket: {error}"
            ));
        }
    };

    if !metadata.file_type().is_socket() {
        return Err(
            "operator socket path already exists and is not a socket; it was not changed"
                .to_owned(),
        );
    }
    if metadata.uid() != parent_metadata.uid() {
        return Err(
            "existing operator socket has an unexpected owner; it was not changed".to_owned(),
        );
    }
    if metadata.mode() & 0o7777 != 0o600 {
        return Err("existing operator socket is not owner-only; it was not changed".to_owned());
    }

    match exchange(path, "startup-check", "ping") {
        Ok(response) if response.ok => {
            Err("Otya local operator service is already running for this installation".to_owned())
        }
        Ok(_) => Err(
            "existing operator socket did not pass the protocol check; it was not changed"
                .to_owned(),
        ),
        Err(error) if is_stale_socket_error(&error) => fs::remove_file(path)
            .map_err(|remove_error| format!("could not remove stale owned socket: {remove_error}")),
        Err(error) => Err(format!(
            "existing operator socket cannot be safely checked: {error}"
        )),
    }
}

fn is_stale_socket_error(message: &str) -> bool {
    message.contains("Connection refused")
        || message.contains("No such file or directory")
        || message.contains("Connection reset")
}

fn is_same_socket(metadata: &Metadata, identity: &SocketIdentity) -> bool {
    metadata.file_type().is_socket()
        && metadata.dev() == identity.device
        && metadata.ino() == identity.inode
        && metadata.uid() == identity.owner_uid
}

fn serve_connection(mut stream: UnixStream) -> io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_until(b'\n', &mut line)?;

    let response = if read == 0 || line.len() > MAX_REQUEST_BYTES || !line.ends_with(b"\n") {
        error_response(None, "invalid_request")
    } else {
        match serde_json::from_slice::<Request>(&line[..line.len() - 1]) {
            Ok(request) => handle_request(request),
            Err(_) => error_response(None, "invalid_request"),
        }
    };

    let mut output = serde_json::to_vec(&response)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "response serialization failed"))?;
    output.push(b'\n');
    if output.len() > MAX_RESPONSE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "response exceeded limit",
        ));
    }
    stream.write_all(&output)?;
    stream.flush()
}

fn handle_request(request: Request) -> Response {
    if !valid_request_id(&request.id) {
        return error_response(None, "invalid_request_id");
    }
    if request.protocol != PROTOCOL_VERSION {
        return error_response(Some(request.id), "unsupported_protocol_version");
    }

    let result = match request.method.as_str() {
        "ping" => serde_json::json!({
            "service": "otya-engine-local-control",
            "status": "ready"
        }),
        "version" => serde_json::json!({
            "engine_version": env!("CARGO_PKG_VERSION"),
            "protocol_version": PROTOCOL_VERSION,
            "host": "linux"
        }),
        _ => return error_response(Some(request.id), "method_not_allowed"),
    };

    Response {
        protocol: PROTOCOL_VERSION,
        id: Some(request.id),
        ok: true,
        result: Some(result),
        error: None,
    }
}

fn valid_request_id(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_uppercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'-'
        })
}

fn error_response(id: Option<String>, error: &'static str) -> Response {
    Response {
        protocol: PROTOCOL_VERSION,
        id,
        ok: false,
        result: None,
        error: Some(error.to_owned()),
    }
}

fn exchange(socket: &Path, id: &str, method: &str) -> Result<Response, String> {
    let mut stream = UnixStream::connect(socket)
        .map_err(|error| format!("could not connect to local operator service: {error}"))?;
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| format!("could not configure socket timeout: {error}"))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|error| format!("could not configure socket timeout: {error}"))?;

    let request = serde_json::json!({
        "protocol": PROTOCOL_VERSION,
        "id": id,
        "method": method
    });
    let mut encoded = serde_json::to_vec(&request)
        .map_err(|_| "could not encode local operator request".to_owned())?;
    encoded.push(b'\n');
    stream
        .write_all(&encoded)
        .map_err(|error| format!("could not write local operator request: {error}"))?;

    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    let read = reader
        .by_ref()
        .take((MAX_RESPONSE_BYTES + 1) as u64)
        .read_until(b'\n', &mut line)
        .map_err(|error| format!("could not read local operator response: {error}"))?;
    if read == 0 || line.len() > MAX_RESPONSE_BYTES || !line.ends_with(b"\n") {
        return Err(
            "local operator response was missing or exceeded the protocol limit".to_owned(),
        );
    }
    let response: Response = serde_json::from_slice(&line[..line.len() - 1])
        .map_err(|_| "local operator response was invalid".to_owned())?;
    if response.protocol != PROTOCOL_VERSION || response.id.as_deref() != Some(id) {
        return Err("local operator response did not match the request".to_owned());
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::net::UnixListener,
        thread,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn test_socket_path() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "otya-engine-control-{}-{unique}.sock",
            std::process::id()
        ))
    }

    #[test]
    fn rejects_unknown_fields_and_invalid_request_ids() {
        let unknown = br#"{"protocol":1,"id":"a","method":"ping","admin":true}"#;
        assert!(serde_json::from_slice::<Request>(unknown).is_err());
        assert!(!valid_request_id(""));
        assert!(!valid_request_id("../escape"));
        assert!(valid_request_id("client_01"));
    }

    #[test]
    fn rejects_methods_outside_the_read_only_allowlist() {
        let request = Request {
            protocol: PROTOCOL_VERSION,
            id: "client-1".to_owned(),
            method: "shell".to_owned(),
        };
        let response = handle_request(request);
        assert!(!response.ok);
        assert_eq!(response.error.as_deref(), Some("method_not_allowed"));
    }

    #[test]
    fn rejects_unknown_protocol_version() {
        let request = Request {
            protocol: PROTOCOL_VERSION + 1,
            id: "client-1".to_owned(),
            method: "ping".to_owned(),
        };
        let response = handle_request(request);
        assert!(!response.ok);
        assert_eq!(
            response.error.as_deref(),
            Some("unsupported_protocol_version")
        );
    }

    #[test]
    fn ping_and_version_work_over_a_unix_socket() {
        let path = test_socket_path();
        let listener = UnixListener::bind(&path).expect("test socket should bind");
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (stream, _) = listener.accept().expect("test client should connect");
                serve_connection(stream).expect("test request should be served");
            }
        });

        let ping = exchange(&path, "test-1", "ping").expect("ping should work");
        assert!(ping.ok);
        assert_eq!(
            ping.result
                .as_ref()
                .and_then(|value| value.get("status"))
                .and_then(serde_json::Value::as_str),
            Some("ready")
        );

        let version = exchange(&path, "test-2", "version").expect("version should work");
        assert!(version.ok);
        assert_eq!(
            version
                .result
                .as_ref()
                .and_then(|value| value.get("protocol_version"))
                .and_then(serde_json::Value::as_u64),
            Some(u64::from(PROTOCOL_VERSION))
        );
        server.join().expect("test server thread should finish");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn request_id_validation_is_bounded() {
        assert!(valid_request_id(&"x".repeat(64)));
        assert!(!valid_request_id(&"x".repeat(65)));
        assert!(!valid_request_id("with spaces"));
    }
}
