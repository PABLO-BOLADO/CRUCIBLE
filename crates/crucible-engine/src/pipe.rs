//! The local named pipe (docs/20 §7.1, H-174).
//!
//! * One long-lived engine host per installation listens on the single,
//!   well-known local named pipe `\\.\pipe\crucible`.
//! * The pipe is created with `FILE_FLAG_FIRST_PIPE_INSTANCE` (nobody can have
//!   created it earlier to impersonate it) and `PIPE_REJECT_REMOTE_CLIENTS`
//!   (only clients on this machine).
//! * The DACL admits only the SIDs of `roles.toml`, the host's own account and
//!   the administrators group.
//! * **The actor comes from the caller's token**: `ImpersonateNamedPipeClient`,
//!   read the SID from the thread token at `SecurityIdentification` level,
//!   `RevertToSelf`. The actor never travels in the message.
//! * **The client checks the server**: `GetNamedPipeServerProcessId` and the
//!   image of that process, so a fake server cannot squat the pipe name.
//!
//! ⚠️ The Windows APIs were cited from memory in the plan (docs/19 §8); this
//! module is where Phase 0 confirms them.

use crate::auth::Actor;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::FromRawHandle;
use std::path::PathBuf;

// --- documented Windows constants -------------------------------------------
const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const PIPE_UNLIMITED_INSTANCES: u32 = 0xFF;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
// The client asks for **identification** level (docs/20 §7.1, H-174): the host
// reads the caller's SID and can never act as the caller.
const SECURITY_IDENTIFICATION: u32 = 0x0002_0000;
const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
const ERROR_PIPE_BUSY: u32 = 231;
// Confirmed in Phase 0 (docs/19 §8): `ConnectNamedPipe` reports
// ERROR_PIPE_CONNECTED = 535 when the client connected before the server
// called it. 233 is ERROR_PIPE_NOT_CONNECTED, a different condition.
const ERROR_PIPE_CONNECTED: u32 = 535;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const TOKEN_QUERY: u32 = 0x0008;

type Handle = *mut core::ffi::c_void;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn io_error(what: &'static str) -> CrucibleError {
    CrucibleError::new(ErrorCode::Io).with_address(what)
}

/// The security descriptor of the pipe: only the SIDs of `roles.toml`, the
/// host's own account and the administrators group (docs/20 §7.1, H-207).
pub fn pipe_sddl(sids: &[String], host_sid: &str) -> String {
    let mut sddl = String::from("D:P");
    for sid in sids.iter().chain(std::iter::once(&host_sid.to_string())) {
        sddl.push_str(&format!("(A;;GA;;;{sid})"));
    }
    // BUILTIN\Administrators reaches the pipe with only ROLES_ADMIN (H-207):
    // the capability check, not the ACL, is what restricts it.
    sddl.push_str("(A;;GA;;;S-1-5-32-544)");
    sddl
}

/// A server end of the pipe.
#[derive(Debug)]
pub struct ServerPipe {
    handle: Handle,
    name: String,
}

impl ServerPipe {
    /// Creates one instance of the pipe.
    ///
    /// `first` adds `FILE_FLAG_FIRST_PIPE_INSTANCE`: the first instance of the
    /// host refuses to start if the name is already taken, so a fake server
    /// cannot squat it.
    pub fn create(name: &str, sddl: &str, first: bool) -> Result<ServerPipe> {
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1 as REVISION,
        };
        use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
        use windows_sys::Win32::System::Pipes::CreateNamedPipeW;

        let name_w = wide(name);
        let sddl_w = wide(sddl);

        let mut descriptor: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut descriptor_size: u32 = 0;
        // SAFETY: both strings are NUL-terminated and outlive the call; the
        // descriptor is allocated by the API and freed below.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_w.as_ptr(),
                REVISION,
                &mut descriptor,
                &mut descriptor_size,
            )
        };
        if ok == 0 {
            return Err(io_error("pipe: security descriptor"));
        }

        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };

        let open_mode = PIPE_ACCESS_DUPLEX
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let pipe_mode =
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;

        // SAFETY: the name and the attributes are valid for the call; the
        // descriptor stays alive until after the pipe is created.
        let handle = unsafe {
            CreateNamedPipeW(
                name_w.as_ptr(),
                open_mode,
                pipe_mode,
                PIPE_UNLIMITED_INSTANCES,
                65_536,
                65_536,
                0,
                &attributes,
            )
        };
        // SAFETY: the descriptor was allocated by the API above.
        unsafe { windows_sys::Win32::Foundation::LocalFree(descriptor.cast()) };

        if handle == -1isize as Handle {
            return Err(io_error("pipe: CreateNamedPipeW"));
        }
        Ok(ServerPipe {
            handle,
            name: name.to_string(),
        })
    }

    /// Waits for a client to connect.
    pub fn connect(&self) -> Result<()> {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::System::Pipes::ConnectNamedPipe;

        // SAFETY: the handle is valid; no overlapped structure is used.
        let ok = unsafe { ConnectNamedPipe(self.handle, std::ptr::null_mut()) };
        if ok != 0 {
            return Ok(());
        }
        // SAFETY: called immediately after the failed API call.
        let error = unsafe { GetLastError() };
        if error == ERROR_PIPE_CONNECTED {
            return Ok(());
        }
        Err(CrucibleError::new(ErrorCode::Io)
            .with_address(format!("pipe: ConnectNamedPipe (os error {error})")))
    }

    /// The name of the pipe.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The raw handle, for [`caller_identity`] once a client is connected.
    pub fn raw_handle(&self) -> Handle {
        self.handle
    }

    /// Turns the connected handle into a stream the caller owns.
    pub fn into_stream(self) -> Result<std::fs::File> {
        let handle = self.handle;
        std::mem::forget(self);
        // SAFETY: the handle was created by CreateNamedPipeW and is not used
        // again; ownership passes to the File, which closes it on drop.
        Ok(unsafe { std::fs::File::from_raw_handle(handle as _) })
    }
}

impl Drop for ServerPipe {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and is closed exactly once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.handle) };
    }
}

// SAFETY: a `ServerPipe` owns its handle exclusively; the instance is moved
// into exactly one thread, which is the only user of that handle. Windows pipe
// handles may be used from any thread of the creating process.
unsafe impl Send for ServerPipe {}

/// The SID and account name of the client of a connected pipe, read at
/// `SecurityIdentification` level (docs/20 §7.1).
///
/// # Safety
///
/// `handle` must be a pipe handle that this thread owns and that has a
/// connected client; it is passed to `ImpersonateNamedPipeClient`, which
/// dereferences it.
pub unsafe fn caller_identity(handle: Handle) -> Result<Actor> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{
        GetTokenInformation, LookupAccountSidW, TokenUser, TOKEN_USER,
    };
    use windows_sys::Win32::System::Pipes::ImpersonateNamedPipeClient;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    // SAFETY: the pipe handle is valid; impersonation is reverted below on
    // every path.
    let impersonated = unsafe { ImpersonateNamedPipeClient(handle) };
    if impersonated == 0 {
        return Err(io_error("pipe: ImpersonateNamedPipeClient"));
    }

    let result = (|| -> Result<Actor> {
        let mut token: Handle = std::ptr::null_mut();
        // SAFETY: the thread handle is the current thread; the token handle is
        // closed below.
        let ok = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) };
        if ok == 0 {
            return Err(io_error("pipe: OpenThreadToken"));
        }
        let mut size: u32 = 0;
        // SAFETY: a null buffer with a zero size asks for the required size.
        unsafe {
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
        }
        let mut buffer = vec![0u8; size as usize];
        // SAFETY: the buffer is `size` bytes, as the API asked for.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        };
        if ok == 0 {
            // SAFETY: the token handle is valid.
            unsafe { CloseHandle(token) };
            return Err(io_error("pipe: GetTokenInformation"));
        }
        // SAFETY: the buffer holds a TOKEN_USER as the API wrote it.
        let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
        let sid = user.User.Sid;

        let mut text: *mut u16 = std::ptr::null_mut();
        // SAFETY: the SID is valid; the string is allocated by the API and
        // freed below.
        let ok = unsafe { ConvertSidToStringSidW(sid, &mut text) };
        if ok == 0 {
            // SAFETY: the token handle is valid.
            unsafe { CloseHandle(token) };
            return Err(io_error("pipe: ConvertSidToStringSidW"));
        }
        let mut sid_string = String::new();
        let mut cursor = text;
        // SAFETY: the string is NUL-terminated.
        unsafe {
            while *cursor != 0 {
                sid_string.push(
                    char::from_u32(u32::from(*cursor)).unwrap_or(char::REPLACEMENT_CHARACTER),
                );
                cursor = cursor.add(1);
            }
            windows_sys::Win32::Foundation::LocalFree(text.cast());
        }

        // The account name is a convenience for the UI; the SID is the identity.
        let mut name_buffer = vec![0u16; 256];
        let mut domain_buffer = vec![0u16; 256];
        let mut name_len = name_buffer.len() as u32;
        let mut domain_len = domain_buffer.len() as u32;
        let mut use_type: i32 = 0;
        // SAFETY: all buffers are valid and their lengths are passed in.
        let ok = unsafe {
            LookupAccountSidW(
                std::ptr::null(),
                sid,
                name_buffer.as_mut_ptr(),
                &mut name_len,
                domain_buffer.as_mut_ptr(),
                &mut domain_len,
                &mut use_type,
            )
        };
        let name = if ok != 0 {
            let domain = String::from_utf16_lossy(&domain_buffer[..domain_len as usize]);
            let account = String::from_utf16_lossy(&name_buffer[..name_len as usize]);
            format!("{domain}\\{account}")
        } else {
            sid_string.clone()
        };

        // SAFETY: the token handle is valid.
        unsafe { CloseHandle(token) };
        Ok(Actor {
            sid: sid_string,
            name,
        })
    })();

    // SAFETY: reverts the impersonation of this thread, on every path.
    unsafe { windows_sys::Win32::Security::RevertToSelf() };
    result
}

/// The SID of the account that runs this process.
pub fn current_process_sid() -> Result<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: Handle = std::ptr::null_mut();
    // SAFETY: the process handle is the current process; the token is closed below.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 {
        return Err(io_error("process: OpenProcessToken"));
    }
    let mut size: u32 = 0;
    // SAFETY: a null buffer asks for the required size.
    unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size) };
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: the buffer is `size` bytes.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    };
    if ok == 0 {
        // SAFETY: the token handle is valid.
        unsafe { CloseHandle(token) };
        return Err(io_error("process: GetTokenInformation"));
    }
    // SAFETY: the buffer holds a TOKEN_USER as the API wrote it.
    let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the SID is valid; the string is freed below.
    let ok = unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) };
    // SAFETY: the token handle is valid.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        return Err(io_error("process: ConvertSidToStringSidW"));
    }
    let mut sid = String::new();
    let mut cursor = text;
    // SAFETY: the string is NUL-terminated.
    unsafe {
        while *cursor != 0 {
            sid.push(char::from_u32(u32::from(*cursor)).unwrap_or(char::REPLACEMENT_CHARACTER));
            cursor = cursor.add(1);
        }
        windows_sys::Win32::Foundation::LocalFree(text.cast());
    }
    Ok(sid)
}

/// A client end of the pipe.
#[derive(Debug)]
pub struct ClientPipe {
    file: std::fs::File,
}

impl ClientPipe {
    /// Connects to a pipe, checking who the server is before anything is sent
    /// (docs/20 §7.1, H-174).
    ///
    /// The expected image is the path of the engine host executable. A server
    /// whose image is something else is refused: a fake server cannot squat the
    /// pipe name.
    pub fn connect_verified(name: &str, expected_image: &std::path::Path) -> Result<ClientPipe> {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::Storage::FileSystem::CreateFileW;

        let name_w = wide(name);
        // SAFETY: the name is NUL-terminated; no security attributes are used.
        // The security quality of service is what fixes the impersonation
        // level of the server's thread token to identification.
        let handle = unsafe {
            CreateFileW(
                name_w.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                std::ptr::null_mut(),
            )
        };
        if handle == -1isize as Handle {
            // SAFETY: called immediately after the failed API call.
            let error = unsafe { GetLastError() };
            if error == ERROR_PIPE_BUSY {
                return Err(io_error("pipe: busy"));
            }
            return Err(io_error("pipe: connect"));
        }
        // SAFETY: the handle is valid and is owned by the File from here on.
        let file = unsafe { std::fs::File::from_raw_handle(handle as _) };
        let client = ClientPipe { file };

        let pid = client.server_process_id()?;
        let image = process_image(pid)?;
        // Windows paths compare case-insensitively and either separator
        // names the same file: `C:/x/engine.exe` is `C:\x\engine.exe`.
        let normal =
            |path: &std::path::Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
        let expected = normal(expected_image);
        let actual = normal(&image);
        if actual != expected {
            return Err(CrucibleError::new(ErrorCode::Crypto)
                .with_address("pipe: the server process is not the engine host"));
        }
        Ok(client)
    }

    /// The process that serves the pipe.
    pub fn server_process_id(&self) -> Result<u32> {
        use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;

        let mut pid: u32 = 0;
        // SAFETY: the handle is valid and the output is a valid pointer.
        let ok =
            unsafe { GetNamedPipeServerProcessId(self.file.as_raw_handle() as Handle, &mut pid) };
        if ok == 0 {
            return Err(io_error("pipe: GetNamedPipeServerProcessId"));
        }
        Ok(pid)
    }

    /// The stream, for reading and writing frames.
    pub fn stream(&mut self) -> &mut std::fs::File {
        &mut self.file
    }
}

use std::os::windows::io::AsRawHandle;

/// The image of a process, by id.
pub fn process_image(pid: u32) -> Result<PathBuf> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW};

    // SAFETY: the access mask and the id are valid; the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io_error("process: OpenProcess"));
    }
    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: the buffer and its size are valid for the call.
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) };
    // SAFETY: the handle is valid.
    unsafe { CloseHandle(process) };
    if ok == 0 {
        return Err(io_error("process: QueryFullProcessImageNameW"));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..size as usize])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pipe_name(tag: &str) -> String {
        format!(r"\\.\pipe\crucible-test-{}-{}", std::process::id(), tag)
    }

    /// The discretionary ACL a test pipe uses: the running account and the
    /// administrators.
    ///
    /// A pipe whose ACL admits only `S-1-5-32-544` can be opened only by an
    /// **elevated** client: in a normal shell the Administrators group of the
    /// token is deny-only, so `CreateFileW` answers `ERROR_ACCESS_DENIED` and the
    /// client reports `Io` instead of the `Crypto` the test is about. The tests
    /// therefore admit the identity of the test process (D-221).
    fn test_pipe_sddl() -> String {
        let actor = current_process_sid().expect("the identity of the test process");
        format!("D:P(A;;GA;;;{actor})(A;;GA;;;S-1-5-32-544)")
    }

    #[test]
    fn the_sddl_admits_the_roles_the_host_and_the_administrators() {
        let sddl = pipe_sddl(&["S-1-5-21-1-1001".to_string()], "S-1-5-21-1-2000");
        assert!(sddl.starts_with("D:P"));
        assert!(sddl.contains("(A;;GA;;;S-1-5-21-1-1001)"));
        assert!(sddl.contains("(A;;GA;;;S-1-5-21-1-2000)"));
        assert!(sddl.contains("(A;;GA;;;S-1-5-32-544)"));
    }

    #[test]
    fn a_client_reads_its_own_identity_through_the_pipe() {
        let name = test_pipe_name("identity");
        let sddl = test_pipe_sddl();
        let server = ServerPipe::create(&name, &sddl, true).unwrap();
        let expected = current_process_sid().unwrap();

        let join = std::thread::spawn(move || {
            // The server end waits for the client and then reads its identity.
            server.connect().unwrap();
            // SAFETY: the handle is the server's own connected pipe handle.
            unsafe { caller_identity(server.raw_handle()) }.unwrap()
        });

        let mut client =
            ClientPipe::connect_verified(&name, &std::env::current_exe().unwrap()).unwrap();
        let _ = client.stream();
        let actor = join.join().unwrap();
        assert_eq!(
            actor.sid, expected,
            "the actor must be the client's account"
        );
    }

    #[test]
    fn a_client_refuses_a_server_that_is_not_the_engine_host() {
        let name = test_pipe_name("squatter");
        let sddl = test_pipe_sddl();
        let server = ServerPipe::create(&name, &sddl, true).unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let join = std::thread::spawn(move || {
            // The client may connect and leave before this thread runs: the
            // outcome of the connection is not what the test is about.
            let _ = server.connect();
            let _ = done_rx.recv_timeout(std::time::Duration::from_secs(5));
        });
        let err = ClientPipe::connect_verified(
            &name,
            std::path::Path::new(r"C:\nonexistent\crucible-engine.exe"),
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Crypto);
        let _ = done_tx.send(());
        join.join().unwrap();
    }

    #[test]
    fn the_first_instance_refuses_a_name_that_is_taken() {
        let name = test_pipe_name("taken");
        let _first = ServerPipe::create(&name, "D:P(A;;GA;;;S-1-5-32-544)", true).unwrap();
        let second = ServerPipe::create(&name, "D:P(A;;GA;;;S-1-5-32-544)", true);
        assert!(second.is_err(), "a second first instance must be refused");
    }
}
