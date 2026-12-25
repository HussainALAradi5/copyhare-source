//! Waits until a socket that does not block can go on (copyhare-docs: core/transports/adb/adb-runner.md).

use std::net::TcpStream;
use std::os::windows::io::AsRawSocket;
use std::time::Duration;
use windows_sys::Win32::Networking::WinSock::{POLLRDNORM, POLLWRNORM, WSAPOLLFD, WSAPoll};

#[derive(Debug, Clone, Copy)]
pub enum WaitFor {
    Room,
    Data,
}

/// Returns when the socket is ready, broken, or `at_most` has passed; the next try tells which.
pub fn wait_for(socket: &TcpStream, what: WaitFor, at_most: Duration) {
    let mut entry = WSAPOLLFD {
        fd: socket.as_raw_socket() as usize,
        events: match what {
            WaitFor::Room => POLLWRNORM,
            WaitFor::Data => POLLRDNORM,
        },
        revents: 0,
    };
    // SAFETY: `entry` is one valid entry, and the socket stays open while `socket` is borrowed.
    let result = unsafe { WSAPoll(&mut entry, 1, at_most.as_millis() as i32) };
    if result < 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
}
