//! Every ADB call (copyhare-docs: core/transports/adb/adb-runner.md). A call that names a device
//! always passes `-s <serial>` first.

use super::framed_stream::FramedStream;
use super::process::{ProcessResult, hide_console, run_with_timeout};
use super::socket_wait::{WaitFor, wait_for};
use crate::constants::devices::{
    ADB_COMMAND_TIMEOUT, ADB_SERVER_PORT, EMULATOR_PROPERTIES, EMULATOR_SERIAL_PREFIX,
};
use crate::constants::transfers::PHOTO_MODE_ANSWER_TIME;
use crate::enums::devices::connection::UsbMode;
use crate::errors::{AppError, AppResult, codes};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock, RwLockWriteGuard, TryLockError};
use std::time::{Duration, Instant};

/// How often a waiting stream looks whether it was stopped.
const STOP_CHECK: Duration = Duration::from_millis(100);

/// Printed after a shell command so its exit status survives `exec-out`.
const EXIT_MARK: &str = "__COPYHARE_EXIT__";

/// Prints "reads" when the device's tar goes on reading after the end of the archive (Android 17 does), and
/// nothing when it quits there: then the write after the pause ends the group before the second `echo`.
const TAR_END_QUESTION: &str = "{ { head -c 1024 /dev/zero; sleep 0.5; echo x; echo reads >&3; } | \
    tar -tf - >/dev/null 2>&1; } 3>&1";

/// One line of `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AdbDeviceLine {
    pub serial: String,
    /// `device`, `unauthorized`, `offline`, `no permissions`, or another word kept as is.
    pub state: String,
    pub model: Option<String>,
    pub product: Option<String>,
    pub device: Option<String>,
    pub transport_id: Option<String>,
}

#[derive(Default)]
pub struct AdbRunner {
    path: RwLock<Option<PathBuf>>,
    /// Read while a shell command runs, written while CopyHare breaks the connection on purpose.
    in_use: RwLock<()>,
    /// By serial: whether tar on the device waits for the end of its input.
    tar_waits: Mutex<HashMap<String, bool>>,
}

impl AdbRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_path(&self, path: Option<PathBuf>) {
        *self.path.write().unwrap_or_else(|e| e.into_inner()) = path;
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.path.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Runs `adb <args>` within the command timeout; a non-zero exit or a timeout is an error.
    pub fn run(&self, args: &[&str]) -> AppResult<ProcessResult> {
        self.run_within(args, ADB_COMMAND_TIMEOUT)
    }

    fn run_within(&self, args: &[&str], timeout: Duration) -> AppResult<ProcessResult> {
        let path = self.path().ok_or_else(not_available)?;
        let mut command = Command::new(&path);
        command.args(args);
        let result = run_with_timeout(command, timeout).map_err(|error| {
            tracing::warn!(%error, path = %path.display(), "adb could not start");
            not_available()
        })?;
        if result.code.is_none() {
            tracing::warn!(?args, "adb timed out");
            return Err(AppError::new(codes::ADB_COMMAND_FAILED, "adb timed out"));
        }
        if !result.success() {
            return Err(map_adb_failure(&result.stderr, &result.stdout_text()));
        }
        Ok(result)
    }

    /// Runs a shell command on one device and returns its output; a non-zero exit status is an error.
    pub fn shell(&self, serial: &str, command: &str) -> AppResult<String> {
        let script = format!("{command}; echo {EXIT_MARK}$?");
        let output = self
            .run(&["-s", serial, "exec-out", &script])?
            .stdout_text();
        let (body, status) = split_exit_mark(&output);
        match status {
            Some(0) => Ok(body),
            _ => {
                tracing::warn!(serial, command, ?status, "device command failed");
                Err(map_adb_failure("", &body))
            }
        }
    }

    /// Runs a shell command and returns its output (stderr included) with the exit status, without
    /// treating a non-zero status as an error: callers map the device's own messages.
    /// Talks to the ADB server's port straight away, which saves starting `adb.exe` (about 100 to 200 ms
    /// a call); falls back to `adb.exe` when the server does not answer.
    pub fn shell_status(&self, serial: &str, command: &str) -> AppResult<(String, Option<i32>)> {
        self.shell_status_within(serial, command, ADB_COMMAND_TIMEOUT)
    }

    /// `shell_status` for commands that may run long and print nothing meanwhile (deleting a big folder).
    pub fn shell_status_within(
        &self,
        serial: &str,
        command: &str,
        timeout: Duration,
    ) -> AppResult<(String, Option<i32>)> {
        let _in_use = self.in_use.read().unwrap_or_else(|e| e.into_inner());
        self.shell_now(serial, command, timeout)
    }

    /// Keeps other shell commands waiting while the returned guard lives; `None` while one is running.
    pub fn hold_commands(&self) -> Option<RwLockWriteGuard<'_, ()>> {
        match self.in_use.try_write() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Like `shell_status_within`, also while commands are held back.
    pub(super) fn shell_now(
        &self,
        serial: &str,
        command: &str,
        timeout: Duration,
    ) -> AppResult<(String, Option<i32>)> {
        let script = format!("{{ {command}; }} 2>&1; echo {EXIT_MARK}$?");
        let output = match exec_over_server(serial, &script, timeout) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(ServerExec::Refused(message)) => return Err(map_adb_failure(&message, "")),
            Err(ServerExec::Unavailable) => self
                .run_within(&["-s", serial, "exec-out", &script], timeout)?
                .stdout_text(),
        };
        complete_answer(&output)
    }

    /// Whether the device answers a small question in time. Never starts `adb.exe`.
    pub fn answers(&self, serial: &str, timeout: Duration) -> bool {
        let script = format!("echo {EXIT_MARK}0");
        exec_over_server(serial, &script, timeout)
            .is_ok_and(|bytes| split_exit_mark(&String::from_utf8_lossy(&bytes)).1 == Some(0))
    }

    /// The USB mode the device is in; `None` when its Android version cannot say.
    pub fn usb_mode(&self, serial: &str) -> AppResult<Option<UsbMode>> {
        let (answer, status) =
            self.shell_now(serial, "svc usb getFunctions", PHOTO_MODE_ANSWER_TIME)?;
        Ok((status == Some(0))
            .then(|| UsbMode::parse(&answer))
            .flatten())
    }

    /// Switches the USB mode. The connection may break before the answer, so only a missing ADB is an error;
    /// `usb_mode` tells whether it worked.
    pub fn set_usb_mode(&self, serial: &str, mode: UsbMode) -> AppResult<()> {
        let command = format!("svc usb setFunctions {}", mode.word());
        match self.shell_now(serial, command.trim_end(), PHOTO_MODE_ANSWER_TIME) {
            Err(error) if error.code == codes::ADB_NOT_AVAILABLE => Err(error),
            _ => Ok(()),
        }
    }

    /// Starts a command on the device with a writable stdin (tar upload); no timeout.
    pub fn exec_in(&self, serial: &str, command: &str) -> AppResult<AdbStream> {
        self.stream(serial, "exec-in", command, true)
    }

    /// Starts a command on the device with a readable stdout (tar download); no timeout.
    pub fn exec_out(&self, serial: &str, command: &str) -> AppResult<AdbStream> {
        self.stream(serial, "exec-out", command, false)
    }

    /// Starts a command that reads stdin and reports its exit status: the ADB server socket carries both
    /// ways; without a server it falls back to `exec-in`, which gives no status. A write or the final read
    /// that makes no progress for `stall` fails with `STREAM_FAILED`.
    pub fn exec_stream(
        &self,
        serial: &str,
        command: &str,
        stall: Duration,
    ) -> AppResult<ExecStream> {
        if self.tar_waits(serial) {
            let service = format!("shell,v2,raw:{{ {command}; }} 2>&1");
            match open_service(serial, &service, stall) {
                Ok(socket) => return Ok(ExecStream::Framed(FramedStream::over(socket, stall)?)),
                Err(ServerExec::Refused(message)) => return Err(map_adb_failure(&message, "")),
                Err(ServerExec::Unavailable) => {}
            }
        }
        let script = format!("{{ {command}; }} 2>&1; echo {EXIT_MARK}$?");
        match open_service(serial, &format!("exec:{script}"), stall) {
            Ok(socket) => Ok(ExecStream::over(socket, stall)?),
            Err(ServerExec::Refused(message)) => Err(map_adb_failure(&message, "")),
            Err(ServerExec::Unavailable) => Ok(ExecStream::Process(self.exec_in(serial, command)?)),
        }
    }

    /// Asked once for each device, about half a second. No answer counts as "quits", and is asked again.
    fn tar_waits(&self, serial: &str) -> bool {
        let known = |map: &HashMap<String, bool>| map.get(serial).copied();
        let mut asked = self.tar_waits.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(waits) = known(&asked) {
            return waits;
        }
        let answer = self.shell_status(serial, TAR_END_QUESTION);
        let Some(waits) = answer.ok().and_then(|answer| says_tar_waits(&answer)) else {
            tracing::warn!("the device did not say how its tar ends");
            return false;
        };
        tracing::info!(waits, "how tar on the device ends");
        asked.insert(serial.to_string(), waits);
        waits
    }

    /// Starts a command whose input and output are both needed; what it prints is followed by its exit mark.
    /// Only the ADB server's port can carry both. `adb.exe` starts the server when it is not running.
    pub fn exec_duplex(
        &self,
        serial: &str,
        command: &str,
        stall: Duration,
    ) -> AppResult<TcpStream> {
        let service = format!("exec:{{ {command}; }} 2>&1; echo {EXIT_MARK}$?");
        let mut started = false;
        loop {
            match open_service(serial, &service, stall) {
                Ok(socket) => {
                    socket.set_write_timeout(Some(stall))?;
                    let _ = socket.set_nodelay(true);
                    return Ok(socket);
                }
                Err(ServerExec::Refused(message)) => return Err(map_adb_failure(&message, "")),
                Err(ServerExec::Unavailable) if !started => {
                    started = true;
                    self.run(&["start-server"])?;
                }
                Err(ServerExec::Unavailable) => {
                    return Err(AppError::new(
                        codes::STREAM_FAILED,
                        "The ADB server does not answer",
                    ));
                }
            }
        }
    }

    pub fn list_devices(&self) -> AppResult<Vec<AdbDeviceLine>> {
        Ok(parse_devices(&self.run(&["devices", "-l"])?.stdout_text()))
    }

    /// One device property, or `None` when it cannot be read.
    pub fn getprop(&self, serial: &str, name: &str) -> Option<String> {
        self.shell(serial, &format!("getprop {name}"))
            .ok()
            .map(|v| v.trim().to_string())
    }

    pub fn restart_server(&self) -> AppResult<()> {
        self.run(&["kill-server"])?;
        self.run(&["start-server"])?;
        Ok(())
    }

    fn stream(&self, serial: &str, mode: &str, command: &str, input: bool) -> AppResult<AdbStream> {
        let path = self.path().ok_or_else(not_available)?;
        let mut process = Command::new(path);
        process
            .args(["-s", serial, mode, command])
            .stderr(Stdio::piped());
        if input {
            process.stdin(Stdio::piped()).stdout(Stdio::null());
        } else {
            process.stdin(Stdio::null()).stdout(Stdio::piped());
        }
        hide_console(&mut process);
        let child = process.spawn().map_err(|_| not_available())?;
        Ok(AdbStream { child })
    }
}

/// A running `exec-in` or `exec-out`: write to `input()` or read from `output()`, then `finish()`.
pub struct AdbStream {
    child: Child,
}

impl AdbStream {
    pub fn input(&mut self) -> Option<&mut impl Write> {
        self.child.stdin.as_mut()
    }

    pub fn output(&mut self) -> Option<&mut impl Read> {
        self.child.stdout.as_mut()
    }

    /// Closes the input, waits for the process, and turns a failure into the matching error.
    pub fn finish(mut self) -> AppResult<()> {
        drop(self.child.stdin.take());
        let status = self.child.wait()?;
        let mut stderr = String::new();
        if let Some(mut pipe) = self.child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        if status.success() {
            Ok(())
        } else {
            Err(map_adb_failure(&stderr, ""))
        }
    }
}

/// A command fed through stdin: write the data, then `finish` for what it printed and its exit status.
pub enum ExecStream {
    /// Never blocks: a write or read stuck in Windows could not be ended from another thread.
    Socket {
        socket: TcpStream,
        stall: Duration,
    },
    /// For a device whose tar waits for the end of its input, which only this way can tell it.
    Framed(FramedStream),
    Process(AdbStream),
}

impl Write for ExecStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.write_unless(buf, &AtomicBool::new(false))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Socket { socket, .. } => socket.flush(),
            Self::Framed(_) => Ok(()),
            Self::Process(process) => process.input().map_or(Ok(()), |input| input.flush()),
        }
    }
}

impl ExecStream {
    pub(crate) fn over(socket: TcpStream, stall: Duration) -> std::io::Result<Self> {
        socket.set_nonblocking(true)?;
        let _ = socket.set_nodelay(true);
        Ok(Self::Socket { socket, stall })
    }

    /// Writes some of `buf`. While the other side takes nothing it waits, until `stop` or the stall time.
    pub fn write_unless(&mut self, buf: &[u8], stop: &AtomicBool) -> std::io::Result<usize> {
        match self {
            Self::Socket { socket, stall } => {
                patiently(socket, WaitFor::Room, *stall, stop, || {
                    (&*socket).write(buf)
                })
            }
            Self::Framed(stream) => stream.write_unless(buf, stop),
            Self::Process(process) => match process.input() {
                Some(input) => input.write(buf),
                None => Err(std::io::ErrorKind::BrokenPipe.into()),
            },
        }
    }

    /// Waits for the command to end after the data is written. The socket stays open both ways: the
    /// device's tar exits on the end-of-archive blocks, and closing half of the socket resets it.
    /// Returns the output and the exit status; `None` when the fallback cannot tell.
    pub fn finish(self, stop: &AtomicBool) -> AppResult<(String, Option<i32>)> {
        let (socket, stall) = match self {
            Self::Socket { socket, stall } => (socket, stall),
            Self::Framed(stream) => return stream.finish(stop),
            Self::Process(process) => {
                return process.finish().map(|()| (String::new(), None));
            }
        };
        let mut output = Vec::new();
        let mut block = [0u8; 4096];
        loop {
            match patiently(&socket, WaitFor::Data, stall, stop, || {
                (&socket).read(&mut block)
            }) {
                Ok(0) => break,
                Ok(n) => output.extend_from_slice(&block[..n]),
                Err(error)
                    if output
                        .windows(EXIT_MARK.len())
                        .any(|w| w == EXIT_MARK.as_bytes()) =>
                {
                    tracing::debug!(%error, "stream closed after the exit status");
                    break;
                }
                Err(error) => {
                    return Err(AppError::new(
                        codes::STREAM_FAILED,
                        format!("The device stopped answering: {error}"),
                    ));
                }
            }
        }
        let text = String::from_utf8_lossy(&output).into_owned();
        let (text, status) = split_exit_mark(&text);
        if status.is_none() {
            return Err(AppError::new(
                codes::STREAM_FAILED,
                "The device closed the stream before it finished",
            ));
        }
        Ok((text, status))
    }
}

/// Tries `step` on a socket that does not block until it is done, `stop` is set, or `stall` has passed.
pub(super) fn patiently(
    socket: &TcpStream,
    wait: WaitFor,
    stall: Duration,
    stop: &AtomicBool,
    mut step: impl FnMut() -> std::io::Result<usize>,
) -> std::io::Result<usize> {
    let started = Instant::now();
    loop {
        match step() {
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            done => return done,
        }
        if stop.load(Ordering::Relaxed) {
            return Err(ErrorKind::ConnectionAborted.into());
        }
        if started.elapsed() >= stall {
            return Err(ErrorKind::TimedOut.into());
        }
        wait_for(socket, wait, STOP_CHECK);
    }
}

/// Parses `adb devices -l`, skipping the header, daemon notes, and blank lines.
pub fn parse_devices(output: &str) -> Vec<AdbDeviceLine> {
    output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("List of devices") && !l.starts_with('*'))
        .filter_map(parse_device_line)
        .collect()
}

fn parse_device_line(line: &str) -> Option<AdbDeviceLine> {
    let mut words = line.split_whitespace().peekable();
    let serial = words.next()?.to_string();
    // "no permissions" is two words; later fields are key:value pairs.
    let mut state = Vec::new();
    while let Some(word) = words.peek() {
        if word.contains(':') {
            break;
        }
        state.push(words.next()?);
    }
    let mut parsed = AdbDeviceLine {
        serial,
        state: state.join(" "),
        ..Default::default()
    };
    if parsed.state.starts_with("no permissions") {
        parsed.state = "no permissions".into();
    }
    for pair in words {
        if let Some((key, value)) = pair.split_once(':') {
            let value = Some(value.to_string());
            match key {
                "model" => parsed.model = value,
                "product" => parsed.product = value,
                "device" => parsed.device = value,
                "transport_id" => parsed.transport_id = value,
                _ => {}
            }
        }
    }
    (!parsed.state.is_empty()).then_some(parsed)
}

/// An emulator: an `emulator-` serial, or a `host:port` device whose qemu property is 1.
pub fn is_emulator(serial: &str, read_property: impl Fn(&str) -> Option<String>) -> bool {
    if serial.starts_with(EMULATOR_SERIAL_PREFIX) {
        return true;
    }
    serial.contains(':')
        && EMULATOR_PROPERTIES
            .iter()
            .any(|p| read_property(p).as_deref().map(str::trim) == Some("1"))
}

/// Why a command could not go through the ADB server port.
enum ServerExec {
    /// No server on the port, or the request does not fit its protocol: use `adb.exe`.
    Unavailable,
    /// The server answered FAIL (device gone, unauthorized): its message.
    Refused(String),
}

/// Longest request the server's 4-hex-digit length allows.
const SERVER_REQUEST_MAX: usize = 0xFFFF;

/// Runs `exec:<script>` on one device through the ADB server: `host:transport:<serial>`, then the service.
fn exec_over_server(serial: &str, script: &str, timeout: Duration) -> Result<Vec<u8>, ServerExec> {
    let mut stream = open_service(serial, &format!("exec:{script}"), timeout)?;
    let mut output = Vec::new();
    stream.read_to_end(&mut output).map_err(|error| {
        ServerExec::Refused(match error.kind() {
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => "adb timed out".into(),
            _ => "device closed the connection".into(),
        })
    })?;
    Ok(output)
}

/// Connects to the ADB server, selects the device, and opens `service`; reads time out after `timeout`.
fn open_service(serial: &str, service: &str, timeout: Duration) -> Result<TcpStream, ServerExec> {
    if service.len() > SERVER_REQUEST_MAX {
        return Err(ServerExec::Unavailable);
    }
    let address = SocketAddr::from(([127, 0, 0, 1], ADB_SERVER_PORT));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(300))
        .map_err(|_| ServerExec::Unavailable)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|_| ServerExec::Unavailable)?;
    let mut request = |text: &str| -> Result<(), ServerExec> {
        stream
            .write_all(format!("{:04x}{text}", text.len()).as_bytes())
            .map_err(|_| ServerExec::Unavailable)?;
        let mut status = [0u8; 4];
        stream
            .read_exact(&mut status)
            .map_err(|_| ServerExec::Unavailable)?;
        match &status {
            b"OKAY" => Ok(()),
            b"FAIL" => {
                let mut length = [0u8; 4];
                let _ = stream.read_exact(&mut length);
                let length = std::str::from_utf8(&length)
                    .ok()
                    .and_then(|h| usize::from_str_radix(h, 16).ok())
                    .unwrap_or(0);
                let mut message = vec![0u8; length.min(4096)];
                let _ = stream.read_exact(&mut message);
                Err(ServerExec::Refused(
                    String::from_utf8_lossy(&message).into_owned(),
                ))
            }
            _ => Err(ServerExec::Unavailable),
        }
    };
    request(&format!("host:transport:{serial}"))?;
    request(service)?;
    Ok(stream)
}

/// The internal version of the ADB server already listening (41 for "1.0.41"), without starting one.
pub fn server_version() -> Option<u32> {
    let address = SocketAddr::from(([127, 0, 0, 1], ADB_SERVER_PORT));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(300)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let request = "host:version";
    stream
        .write_all(format!("{:04x}{request}", request.len()).as_bytes())
        .ok()?;
    let mut reply = [0u8; 12];
    stream.read_exact(&mut reply).ok()?;
    parse_server_version(&reply)
}

fn parse_server_version(reply: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(reply).ok()?;
    let payload = text.strip_prefix("OKAY")?;
    u32::from_str_radix(payload.get(4..8)?, 16).ok()
}

/// The script always prints its exit status last. Without it the connection broke partway, and the output
/// so far must not pass for the whole answer (half a listing would make good copies look missing).
fn complete_answer(output: &str) -> AppResult<(String, Option<i32>)> {
    match split_exit_mark(output) {
        (_, None) => Err(map_adb_failure("device closed the connection", "")),
        answer => Ok(answer),
    }
}

/// The answer to `TAR_END_QUESTION`. Its exit status says nothing: a tar that reads on takes the letter after
/// the archive for a broken entry and fails. Without a status the answer was cut off.
fn says_tar_waits((text, status): &(String, Option<i32>)) -> Option<bool> {
    status.map(|_| text.contains("reads"))
}

pub(crate) fn split_exit_mark(output: &str) -> (String, Option<i32>) {
    match output.rfind(EXIT_MARK) {
        Some(at) => (
            output[..at].to_string(),
            output[at + EXIT_MARK.len()..].trim().parse().ok(),
        ),
        None => (output.to_string(), None),
    }
}

/// Maps ADB's own messages to the codes the UI explains.
fn map_adb_failure(stderr: &str, stdout: &str) -> AppError {
    let text = format!("{stderr}\n{stdout}").to_lowercase();
    let code = if text.contains("unauthorized") {
        codes::DEVICE_UNAUTHORIZED
    } else if text.contains("not found")
        || text.contains("no devices")
        || text.contains("device offline")
        || text.contains("closed")
    {
        codes::DEVICE_DISCONNECTED
    } else {
        codes::ADB_COMMAND_FAILED
    };
    tracing::warn!(stderr = stderr.trim(), code, "adb command failed");
    AppError::new(code, stderr.trim().to_string())
}

fn not_available() -> AppError {
    AppError::new(codes::ADB_NOT_AVAILABLE, "No working adb.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Through a socket that does not block, in pieces and with a reader that stops now and then.
    #[test]
    fn everything_written_arrives_and_the_answer_comes_back() {
        const BLOCKS: usize = 96;
        let block: Vec<u8> = (0..1usize << 20).map(|i| (i * 7 % 251) as u8).collect();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut other, _) = listener.accept().unwrap();
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut got = vec![0u8; block.len()];
                for index in 0..BLOCKS {
                    if index % 32 == 0 {
                        std::thread::sleep(Duration::from_millis(150));
                    }
                    other.read_exact(&mut got).unwrap();
                    assert!(got == block, "block {index}");
                }
                write!(other, "fine{EXIT_MARK}0").unwrap();
                drop(other);
            });
            let mut stream = ExecStream::over(socket, Duration::from_secs(20)).unwrap();
            for _ in 0..BLOCKS {
                stream.write_all(&block).unwrap();
            }
            let answer = stream.finish(&AtomicBool::new(false)).unwrap();
            assert_eq!(answer, ("fine".to_string(), Some(0)));
        });
        let speed = BLOCKS as f64 / started.elapsed().as_secs_f64();
        println!("{speed:.0} MB/s");
    }
    use crate::utilities::common::noise::for_each_case;

    #[test]
    fn an_answer_cut_off_partway_is_a_lost_connection() {
        let whole = format!("f\t5\t1\ta.bin\0{EXIT_MARK}1\n");
        assert_eq!(complete_answer(&whole).unwrap().1, Some(1));
        for cut in ["", "f\t5\t1\ta.bin\0f\t7", &whole[..whole.len() - 2]] {
            assert_eq!(
                complete_answer(cut).unwrap_err().code,
                codes::DEVICE_DISCONNECTED
            );
        }
    }

    #[test]
    fn a_tar_that_reads_on_is_known_although_it_ends_with_an_error() {
        let answer = |text: &str, status| says_tar_waits(&(text.to_string(), status));
        assert_eq!(answer("reads\n", Some(1)), Some(true));
        assert_eq!(answer("reads\n", Some(0)), Some(true));
        assert_eq!(answer("", Some(0)), Some(false));
        assert_eq!(answer("", None), None);
    }

    #[test]
    fn parses_adb_devices_long_output() {
        let output = "* daemon not running; starting now at tcp:5037\r\n* daemon started successfully\r\n\
            List of devices attached\r\n\
            SERIAL01               device product:kalama model:AYN_Thor device:kalama transport_id:1\r\n\
            emulator-5554          device product:sdk_gphone64_x86_64 model:sdk_gphone64_x86_64 device:emu64xa transport_id:2\r\n\
            R58N123               unauthorized usb:1-1 transport_id:3\r\n\
            0123ABC               no permissions (user in plugdev group); see [http://developer.android.com/tools/device.html] usb:1-2 transport_id:4\r\n\
            192.168.1.5:5555      offline transport_id:5\r\n\r\n";
        let lines = parse_devices(output);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0].serial, "SERIAL01");
        assert_eq!(lines[0].state, "device");
        assert_eq!(lines[0].model.as_deref(), Some("AYN_Thor"));
        assert_eq!(lines[0].transport_id.as_deref(), Some("1"));
        assert_eq!(lines[2].state, "unauthorized");
        assert_eq!(lines[3].state, "no permissions");
        assert_eq!(lines[4].state, "offline");
        assert!(parse_devices("List of devices attached\n\n").is_empty());
    }

    #[test]
    fn tells_emulators_from_real_devices() {
        let never = |_: &str| None;
        assert!(is_emulator("emulator-5554", never));
        assert!(
            !is_emulator("SERIAL01", |_| Some("1".into())),
            "USB serials are never asked"
        );
        assert!(is_emulator("127.0.0.1:6520", |p| (p == "ro.boot.qemu")
            .then(|| "1\n".into())));
        assert!(!is_emulator("192.168.1.5:5555", |_| Some("0".into())));
        assert!(!is_emulator("192.168.1.5:5555", never));
    }

    #[test]
    fn reads_the_server_version_reply() {
        assert_eq!(parse_server_version(b"OKAY00040029"), Some(41));
        assert_eq!(parse_server_version(b"FAIL00040029"), None);
    }

    #[test]
    fn splits_the_exit_status_from_shell_output() {
        assert_eq!(
            split_exit_mark("AYN Thor\n__COPYHARE_EXIT__0\n"),
            ("AYN Thor\n".to_string(), Some(0))
        );
        assert_eq!(
            split_exit_mark("df: /x: No such file\n__COPYHARE_EXIT__1").1,
            Some(1)
        );
        assert_eq!(split_exit_mark("cut off").1, None);
    }

    #[test]
    fn maps_adb_messages_to_codes() {
        assert_eq!(
            map_adb_failure("error: device '864f' not found", "").code,
            codes::DEVICE_DISCONNECTED
        );
        assert_eq!(
            map_adb_failure("error: device unauthorized.", "").code,
            codes::DEVICE_UNAUTHORIZED
        );
        assert_eq!(
            map_adb_failure("error: something else", "").code,
            codes::ADB_COMMAND_FAILED
        );
    }

    #[test]
    fn run_without_adb_is_not_available() {
        let runner = AdbRunner::new();
        assert_eq!(
            runner.run(&["version"]).unwrap_err().code,
            codes::ADB_NOT_AVAILABLE
        );
        runner.set_path(Some(PathBuf::from("Z:\\nowhere\\adb.exe")));
        assert_eq!(
            runner.run(&["version"]).unwrap_err().code,
            codes::ADB_NOT_AVAILABLE
        );
    }

    #[test]
    fn damaged_answers_of_adb_never_break_anything() {
        let devices = "List of devices attached\nSERIAL01 device product:thor model:AYN_Thor device:thor transport_id:3\nSERIAL02 no permissions (udev); see [http://x]\n* daemon started\n";
        let answer = format!("some text\n{EXIT_MARK}0\n");
        for_each_case(20_000, |noise| {
            for line in parse_devices(&noise.damage_text(devices)) {
                assert!(!line.serial.is_empty() && !line.state.is_empty());
            }
            let _ = split_exit_mark(&noise.damage_text(&answer));
            let _ = parse_server_version(&noise.damage(b"OKAY00040029"));
        });
    }
}
