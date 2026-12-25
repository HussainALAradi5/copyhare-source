//! A command on the device with a real end of its input: ADB's shell protocol 2, where every piece of data has
//! a header (copyhare-docs: core/transports/adb/adb-runner.md#execstream).

use super::adb_runner::patiently;
use super::socket_wait::WaitFor;
use crate::errors::{AppError, AppResult, codes};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

const INPUT: u8 = 0;
const OUTPUT: u8 = 1;
const ERRORS: u8 = 2;
const EXIT: u8 = 3;
const CLOSE_INPUT: u8 = 4;
const HEADER_BYTES: usize = 5;
const PIECE_MAX_BYTES: usize = 1 << 20;
/// What a command prints is short; a longer piece is no answer of a device.
const ANSWER_MAX_BYTES: usize = 1 << 20;

pub struct FramedStream {
    socket: TcpStream,
    stall: Duration,
    /// Bytes the last header announced and that are still to be written.
    open_bytes: usize,
}

fn header(kind: u8, bytes: usize) -> [u8; HEADER_BYTES] {
    let [a, b, c, d] = (bytes as u32).to_le_bytes();
    [kind, a, b, c, d]
}

impl FramedStream {
    pub(super) fn over(socket: TcpStream, stall: Duration) -> std::io::Result<Self> {
        socket.set_nonblocking(true)?;
        let _ = socket.set_nodelay(true);
        Ok(Self {
            socket,
            stall,
            open_bytes: 0,
        })
    }

    pub(super) fn write_unless(&mut self, buf: &[u8], stop: &AtomicBool) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.open_bytes == 0 {
            let bytes = buf.len().min(PIECE_MAX_BYTES);
            self.write_whole(&header(INPUT, bytes), stop)?;
            self.open_bytes = bytes;
        }
        let piece = &buf[..buf.len().min(self.open_bytes)];
        let written = patiently(&self.socket, WaitFor::Room, self.stall, stop, || {
            (&self.socket).write(piece)
        })?;
        self.open_bytes -= written;
        Ok(written)
    }

    fn write_whole(&self, mut bytes: &[u8], stop: &AtomicBool) -> std::io::Result<()> {
        while !bytes.is_empty() {
            let written = patiently(&self.socket, WaitFor::Room, self.stall, stop, || {
                (&self.socket).write(bytes)
            })?;
            if written == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            bytes = &bytes[written..];
        }
        Ok(())
    }

    fn read_whole(&self, bytes: &mut [u8], stop: &AtomicBool) -> std::io::Result<()> {
        let mut filled = 0;
        while filled < bytes.len() {
            let read = patiently(&self.socket, WaitFor::Data, self.stall, stop, || {
                (&self.socket).read(&mut bytes[filled..])
            })?;
            if read == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            filled += read;
        }
        Ok(())
    }

    /// Ends the command's input and waits for what it printed and its exit status.
    pub(super) fn finish(self, stop: &AtomicBool) -> AppResult<(String, Option<i32>)> {
        self.end_and_listen(stop)
            .map(|(output, status)| (String::from_utf8_lossy(&output).into_owned(), Some(status)))
            .map_err(|error| {
                AppError::new(
                    codes::STREAM_FAILED,
                    format!("The device stopped answering: {error}"),
                )
            })
    }

    fn end_and_listen(&self, stop: &AtomicBool) -> std::io::Result<(Vec<u8>, i32)> {
        if self.open_bytes > 0 {
            return Err(ErrorKind::WriteZero.into());
        }
        self.write_whole(&header(CLOSE_INPUT, 0), stop)?;
        let mut output = Vec::new();
        loop {
            let mut head = [0u8; HEADER_BYTES];
            self.read_whole(&mut head, stop)?;
            let [kind, a, b, c, d] = head;
            let bytes = u32::from_le_bytes([a, b, c, d]) as usize;
            if bytes > ANSWER_MAX_BYTES {
                return Err(ErrorKind::InvalidData.into());
            }
            let mut piece = vec![0u8; bytes];
            self.read_whole(&mut piece, stop)?;
            match kind {
                OUTPUT | ERRORS => {
                    output.extend_from_slice(&piece);
                    output.truncate(ANSWER_MAX_BYTES);
                }
                EXIT => {
                    let status = piece.first().ok_or(ErrorKind::InvalidData)?;
                    return Ok((output, i32::from(*status)));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn pair() -> (FramedStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (device, _) = listener.accept().unwrap();
        let stream = FramedStream::over(socket, Duration::from_secs(20)).unwrap();
        (stream, device)
    }

    fn read_piece(device: &mut TcpStream) -> (u8, Vec<u8>) {
        let mut head = [0u8; HEADER_BYTES];
        device.read_exact(&mut head).unwrap();
        let bytes = u32::from_le_bytes(head[1..].try_into().unwrap());
        let mut piece = vec![0u8; bytes as usize];
        device.read_exact(&mut piece).unwrap();
        (head[0], piece)
    }

    #[test]
    fn the_device_gets_every_byte_then_the_end_and_its_answer_comes_back() {
        let (mut stream, mut device) = pair();
        let data: Vec<u8> = (0..20_000_003u32).map(|i| (i * 7 % 251) as u8).collect();
        std::thread::scope(|scope| {
            let peer = scope.spawn(move || {
                let mut got = Vec::new();
                loop {
                    match read_piece(&mut device) {
                        (INPUT, piece) => got.extend_from_slice(&piece),
                        (kind, _) => {
                            assert_eq!(kind, CLOSE_INPUT);
                            break;
                        }
                    }
                }
                device.write_all(&header(ERRORS, 7)).unwrap();
                device.write_all(b"no room").unwrap();
                device.write_all(&header(EXIT, 1)).unwrap();
                device.write_all(&[2]).unwrap();
                got
            });
            // Pieces of many sizes, as the archive writer sends them.
            for piece in data.chunks(3_333_333) {
                stream.write_all_for_test(piece);
            }
            let answer = stream.finish(&AtomicBool::new(false)).unwrap();
            assert_eq!(answer, ("no room".to_string(), Some(2)));
            assert!(peer.join().unwrap() == data);
        });
    }

    impl FramedStream {
        fn write_all_for_test(&mut self, mut bytes: &[u8]) {
            while !bytes.is_empty() {
                let written = self.write_unless(bytes, &AtomicBool::new(false)).unwrap();
                bytes = &bytes[written..];
            }
        }
    }

    #[test]
    fn a_connection_that_breaks_before_the_status_is_a_failure() {
        for answer in [vec![], header(OUTPUT, 9).to_vec(), header(EXIT, 0).to_vec()] {
            let (stream, mut device) = pair();
            device.write_all(&answer).unwrap();
            device.shutdown(std::net::Shutdown::Write).unwrap();
            let error = stream.finish(&AtomicBool::new(false)).unwrap_err();
            assert_eq!(error.code, codes::STREAM_FAILED);
        }
    }
}
