//! What Windows does differently: sockets with a path, and ending a program
//! together with this one.

use std::io;
use std::net::TcpStream;
use std::os::windows::io::{AsRawHandle, FromRawHandle, FromRawSocket, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::OnceLock;
use windows_sys::Win32::Networking::WinSock::{
    AF_UNIX, INVALID_SOCKET, SOCK_STREAM, SOCKADDR_UN, WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED, WSADATA, WSASocketW, WSAStartup, closesocket, connect as winsock_connect,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// Without a console window of its own.
pub fn quiet(c: &mut Command) -> &mut Command {
    c.creation_flags(0x0800_0000)
}
/// Programs of Windows itself, never one that lies in the current folder.
pub fn system(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("System32").join(name)
}

/// Windows has had these sockets since 2018. They have no port, so the rights
/// of the folder decide who can connect. Only the address differs from TCP.
pub fn connect(path: &Path) -> io::Result<TcpStream> {
    static READY: OnceLock<i32> = OnceLock::new();
    // SAFETY: the structures are plain data and live for the length of each call.
    // The socket is either closed here or handed over to `TcpStream`.
    unsafe {
        let code = *READY.get_or_init(|| WSAStartup(0x0202, &mut std::mem::zeroed::<WSADATA>()));
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code));
        }
        let mut a: SOCKADDR_UN = std::mem::zeroed();
        let name = path.to_str().map(str::as_bytes).filter(|b| b.len() < a.sun_path.len()).ok_or(io::ErrorKind::InvalidFilename)?;
        a.sun_family = AF_UNIX;
        for (to, from) in a.sun_path.iter_mut().zip(name) {
            *to = *from as _;
        }
        let s = WSASocketW(AF_UNIX as i32, SOCK_STREAM, 0, std::ptr::null(), 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
        if s == INVALID_SOCKET {
            return Err(io::Error::last_os_error());
        }
        if winsock_connect(s, (&raw const a).cast(), size_of::<SOCKADDR_UN>() as i32) != 0 {
            let e = io::Error::last_os_error();
            closesocket(s);
            return Err(e);
        }
        Ok(TcpStream::from_raw_socket(s as _))
    }
}

/// Windows ends the program when this is dropped, also when this process is
/// killed. A browser that the program opened is not affected.
pub struct Leash(#[allow(dead_code)] OwnedHandle);
impl Leash {
    pub fn new(c: &Child) -> io::Result<Leash> {
        // SAFETY: the handles are valid, and `OwnedHandle` closes the new one.
        unsafe {
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if j.is_null() {
                return Err(io::Error::last_os_error());
            }
            let l = Leash(OwnedHandle::from_raw_handle(j));
            let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            if SetInformationJobObject(j, JobObjectExtendedLimitInformation, (&raw const i).cast(), size_of_val(&i) as u32) == 0 || AssignProcessToJobObject(j, c.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(l)
        }
    }
}
