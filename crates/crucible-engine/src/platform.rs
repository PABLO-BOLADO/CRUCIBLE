//! Platform probes used by the minimal GATE 0 (docs/04 GATE 0, docs/15 §1.1).
//!
//! The assertions of GATE 0 ask the operating system questions that CRUCIBLE
//! cannot answer by itself. Every question goes through the [`Probes`] trait,
//! so that the assertions are testable without touching the machine, and so
//! that a probe that cannot answer says **unavailable** instead of guessing
//! (D10).
//!
//! | Assertion | Question | Mechanism in Phase 0 |
//! | --- | --- | --- |
//! | #1 | Is the data root under a synced folder? | Textual inspection of the configured path; no symlink resolution, no network |
//! | #2 | Is the data volume BitLocker-encrypted? | `manage-bde -status <volume>`; when it reports that privileges are missing, the read-only shell property `System.Volume.BitLockerProtection`; see Q-07 |
//! | #4 | Are the executables signed by the pinned publisher? | The publisher thumbprint is a configuration value; without one the profile is `dev_unsigned` (docs/15 §2.1); see Q-13 |
//! | #5 | Does `K` unwrap? | The engine's key derivation against the docs/02 vector, plus the project key when one exists; see Q-08 |
//! | #11 | Is WER disabled for the CRUCIBLE executables? | `HKCU\Software\Microsoft\Windows\Windows Error Reporting`; see Q-09 |

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use std::path::Path;

/// Outcome of the BitLocker probe (GATE 0 #2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitLocker {
    /// The volume is fully encrypted and protected.
    Encrypted,
    /// The volume is not encrypted.
    NotEncrypted,
    /// The status could not be established; the reason is recorded.
    Unavailable(String),
}

impl BitLocker {
    /// Textual form recorded in the manifest.
    pub fn as_str(&self) -> &'static str {
        match self {
            BitLocker::Encrypted => "ENCRYPTED",
            BitLocker::NotEncrypted => "NOT_ENCRYPTED",
            BitLocker::Unavailable(_) => "UNAVAILABLE",
        }
    }

    /// The detail recorded in the manifest: which probe answered and, for the
    /// shell property, the raw value it returned.
    pub fn reason(&self) -> Option<&str> {
        match self {
            BitLocker::Encrypted => {
                Some("probe=shell_property or manage_bde: raw=1 (BitLocker protection on)")
            }
            BitLocker::NotEncrypted => Some("probe=manage_bde: fully decrypted/not encrypted"),
            BitLocker::Unavailable(reason) => Some(reason.as_str()),
        }
    }
}

/// Outcome of the Windows Error Reporting probe (GATE 0 #11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wer {
    /// WER is disabled for the account, or every executable is excluded.
    Disabled,
    /// WER is active for at least one executable.
    Enabled(Vec<String>),
    /// The policy could not be read; the reason is recorded.
    Unavailable(String),
}

impl Wer {
    /// Textual form recorded in the manifest.
    pub fn as_str(&self) -> &'static str {
        match self {
            Wer::Disabled => "DISABLED",
            Wer::Enabled(_) => "ENABLED",
            Wer::Unavailable(_) => "UNAVAILABLE",
        }
    }

    /// The executables that are still covered, or the reason.
    pub fn detail(&self) -> Option<String> {
        match self {
            Wer::Disabled => None,
            Wer::Enabled(list) => Some(list.join(",")),
            Wer::Unavailable(reason) => Some(reason.clone()),
        }
    }
}

/// Signature profile of the executables (GATE 0 #4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureProfile {
    /// Signed by the pinned publisher.
    Signed { publisher: String },
    /// Not signed: the `dev_unsigned` profile (docs/15 §2.1).
    Unsigned,
    /// The signature could not be checked.
    Unavailable(String),
}

impl SignatureProfile {
    /// Textual form recorded in the manifest.
    pub fn as_str(&self) -> &'static str {
        match self {
            SignatureProfile::Signed { .. } => "SIGNED",
            SignatureProfile::Unsigned => "DEV_UNSIGNED",
            SignatureProfile::Unavailable(_) => "UNAVAILABLE",
        }
    }
}

/// The questions GATE 0 asks the operating system.
pub trait Probes: Send + Sync {
    /// Is the data root inside a synced folder? (GATE 0 #1)
    fn data_root_is_synced(&self, data_root: &str) -> bool;

    /// Is the volume of the data root BitLocker-encrypted? (GATE 0 #2)
    fn bitlocker(&self, data_root: &str) -> BitLocker;

    /// Signature profile of the executables. (GATE 0 #4)
    fn signature_profile(&self, publisher_thumbprint: Option<&str>) -> SignatureProfile;

    /// Is WER disabled for these executables? (GATE 0 #11)
    fn wer(&self, executables: &[String]) -> Wer;

    /// Free bytes on the volume of a path, available to the caller (GATE 0
    /// #14). `None` when the question cannot be answered; the assertion then
    /// fails rather than guessing (D10).
    fn free_bytes(&self, path: &str) -> Option<u64>;
}

/// The real Windows implementation.
#[derive(Debug, Default)]
pub struct WindowsProbes;

impl Probes for WindowsProbes {
    fn data_root_is_synced(&self, data_root: &str) -> bool {
        let lower = data_root.to_lowercase();
        [
            "onedrive",
            "dropbox",
            "google drive",
            "icloud",
            "sync",
            "sharepoint",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
    }

    fn bitlocker(&self, data_root: &str) -> BitLocker {
        let Some(volume) = volume_of(data_root) else {
            return BitLocker::Unavailable("data root has no volume letter".to_string());
        };
        let mut manage_bde = std::process::Command::new("manage-bde");
        manage_bde.arg("-status").arg(&volume);
        no_window(&mut manage_bde);
        let output = match manage_bde.output() {
            Ok(output) => output,
            Err(_) => return BitLocker::Unavailable("manage-bde could not be started".to_string()),
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let probe = parse_manage_bde(output.status.success(), &stdout, &stderr);
        if probe == ManageProbe::LacksPrivileges {
            // manage-bde only reports that it lacks privileges; fall back to a
            // read-only probe that needs none.
            let shell = query_shell_bitlocker_property(&volume);
            decide_bitlocker(probe, shell)
        } else {
            decide_bitlocker(probe, Err("not queried: manage-bde answered".to_string()))
        }
    }

    fn signature_profile(&self, publisher_thumbprint: Option<&str>) -> SignatureProfile {
        match publisher_thumbprint {
            // Q-13: with a pinned publisher the host verifies the executables
            // with `WinVerifyTrust` and `WTD_REVOKE_NONE` (docs/14 §7, H-204).
            // That path belongs to Phase 7, with the installer and the release
            // manifest; Phase 0 has no certificate, so it reports honestly.
            Some(thumbprint) => SignatureProfile::Unavailable(format!(
                "Authenticode verification of publisher {thumbprint} is not implemented in Phase 0"
            )),
            None => SignatureProfile::Unsigned,
        }
    }

    fn wer(&self, executables: &[String]) -> Wer {
        match wer_registry_state(executables) {
            Ok(state) => state,
            Err(err) => {
                Wer::Unavailable(format!("{}: {}", err.code, err.address.unwrap_or_default()))
            }
        }
    }

    fn free_bytes(&self, path: &str) -> Option<u64> {
        free_bytes_of(path)
    }
}

/// Free bytes on the volume of `path`, available to the caller (GATE 0 #14).
#[cfg(windows)]
pub fn free_bytes_of(path: &str) -> Option<u64> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut available: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path and the three outputs are
    // valid for the call.
    let ok =
        unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut total_free) };
    if ok == 0 {
        None
    } else {
        Some(available)
    }
}

/// Free bytes on the volume of `path`; nothing is answered off Windows.
#[cfg(not(windows))]
pub fn free_bytes_of(_path: &str) -> Option<u64> {
    None
}

/// Flushes the directory entry of `path` to the volume (best effort on
/// Windows): after an atomic rename, a power cut must not lose the name.
#[cfg(windows)]
pub fn sync_directory(path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: the path is a NUL-terminated wide string that outlives the call;
    // the handle is closed before returning.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `handle` was opened above and is valid until `CloseHandle`.
    let ok = unsafe { FlushFileBuffers(handle) };
    // SAFETY: the handle is closed exactly once.
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Flushes the directory entry of `path`; no-op off Windows.
#[cfg(not(windows))]
pub fn sync_directory(path: &Path) -> std::io::Result<()> {
    std::fs::File::open(path)?.sync_all()
}

/// The volume of a path, as `X:` (GATE 0 #2).
pub fn volume_of(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()));
    }
    None
}

/// What the `manage-bde -status` answer means.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ManageProbe {
    /// A state was reported: it decides the outcome by itself.
    Encrypted,
    /// A state was reported: the volume is fully decrypted.
    NotEncrypted,
    /// `manage-bde` refused because the process lacks privileges.
    LacksPrivileges,
    /// Any other failure or output: no fallback, the reason is recorded.
    Other(String),
}

/// Classifies the `manage-bde -status` output.
///
/// Locale-independent recognition: the percentage and the state words of the
/// English and Spanish installations. Only a non-zero exit that names missing
/// privileges allows the fallback probe; a state that manage-bde reports always
/// wins.
fn parse_manage_bde(success: bool, stdout: &str, stderr: &str) -> ManageProbe {
    if success {
        let text = stdout.to_lowercase();
        let fully = text.contains("fully encrypted")
            || text.contains("totalmente cifrado")
            || text.contains("fullyencrypted");
        let percentage = text.contains("100.0%") || text.contains("100,0%");
        if fully && percentage {
            return ManageProbe::Encrypted;
        }
        if text.contains("fully decrypted")
            || text.contains("totalmente descifrado")
            || text.contains("not encrypted")
            || text.contains("no cifrado")
        {
            return ManageProbe::NotEncrypted;
        }
        return ManageProbe::Other("manage-bde output was not recognised".to_string());
    }
    let combined = format!("{stdout} {stderr}").to_lowercase();
    let lacks_privileges = [
        "administrativ",
        "administrator",
        "privileg",
        "elevat",
        "permission",
        "permiso",
        "access is denied",
        "acceso denegado",
        "derechos",
    ]
    .iter()
    .any(|needle| combined.contains(needle));
    if lacks_privileges {
        ManageProbe::LacksPrivileges
    } else {
        ManageProbe::Other("manage-bde refused without a status".to_string())
    }
}

/// Builds the PowerShell command that reads the shell property for `volume`.
///
/// The volume is interpolated into the script, so it must be exactly one ASCII
/// letter and a colon; anything else is refused.
fn shell_property_script(volume: &str) -> Option<String> {
    let bytes = volume.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    Some(format!(
        "(New-Object -ComObject Shell.Application).NameSpace('{volume}').Self.ExtendedProperty('System.Volume.BitLockerProtection')"
    ))
}

/// Runs a command and waits for it up to `timeout`; on timeout the child is
/// killed and the call fails.
fn run_with_timeout(
    command: &mut std::process::Command,
    timeout: std::time::Duration,
) -> std::result::Result<std::process::Output, String> {
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start: {err}"))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|err| format!("could not read output: {err}"))
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("timed out after {} seconds", timeout.as_secs()));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not wait: {err}"));
            }
        }
    }
}

/// Reads `System.Volume.BitLockerProtection` for `volume` through PowerShell's
/// `Shell.Application` COM object (read-only, no elevation).
///
/// Values of the Windows shell property `System.Volume.BitLockerProtection`
/// (Microsoft Learn, "System.Volume.BitLockerProtection" property): 1 means
/// BitLocker protection is active; 0 means BitLocker is not enabled; 2, 3, 5
/// and every other value are transitional, suspended or unknown states. Only 1
/// is treated as encrypted here. A doubt is never converted into ENCRYPTED.
fn bitlocker_from_shell_property(raw: &str) -> BitLocker {
    let trimmed = raw.trim();
    if trimmed == "1" {
        return BitLocker::Encrypted;
    }
    let clean: String = trimmed
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(64)
        .collect();
    let shown = if clean.trim().is_empty() {
        "<empty>".to_string()
    } else {
        clean
    };
    BitLocker::Unavailable(format!(
        "probe=shell_property raw={shown}: System.Volume.BitLockerProtection is not 1 (not verified as encrypted)"
    ))
}

/// The pure decision: manage-bde's state wins; missing privileges fall back to
/// the shell property; any other answer is `UNAVAILABLE`.
fn decide_bitlocker(manage: ManageProbe, shell: std::result::Result<String, String>) -> BitLocker {
    match manage {
        ManageProbe::Encrypted => BitLocker::Encrypted,
        ManageProbe::NotEncrypted => BitLocker::NotEncrypted,
        ManageProbe::LacksPrivileges => match shell {
            Ok(raw) => bitlocker_from_shell_property(&raw),
            Err(err) => BitLocker::Unavailable(format!("probe=shell_property raw=<error>: {err}")),
        },
        ManageProbe::Other(reason) => BitLocker::Unavailable(reason),
    }
}

/// Runs the read-only shell-property probe with the system PowerShell.
#[cfg(windows)]
fn query_shell_bitlocker_property(volume: &str) -> std::result::Result<String, String> {
    let Some(script) = shell_property_script(volume) else {
        return Err("invalid volume letter".to_string());
    };
    let system_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let powershell = system_root
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if !powershell.is_file() {
        return Err(format!(
            "powershell.exe not found at {}",
            powershell.display()
        ));
    }
    let mut command = std::process::Command::new(&powershell);
    no_window(&mut command);
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let output = run_with_timeout(&mut command, std::time::Duration::from_secs(10))?;
    if !output.status.success() {
        return Err(format!(
            "powershell exited with {}",
            output.status.code().unwrap_or(-1)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// The shell-property probe off Windows always fails.
#[cfg(not(windows))]
fn query_shell_bitlocker_property(_volume: &str) -> std::result::Result<String, String> {
    Err("not a Windows host".to_string())
}

/// Reads the WER policy of the current account.
#[cfg(windows)]
fn wer_registry_state(executables: &[String]) -> Result<Wer> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    };

    const SUBKEY: &str = r"Software\Microsoft\Windows\Windows Error Reporting";
    const EXCLUDED: &str =
        r"Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Reads a DWORD; `Ok(None)` when the value does not exist.
    fn read_dword(key: HKEY, name: &str) -> Option<u32> {
        let mut value: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let mut kind: u32 = 0;
        let name_w = wide(name);
        // SAFETY: the buffer, its size and the name are valid for the call.
        let status = unsafe {
            RegQueryValueExW(
                key,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut size,
            )
        };
        if status == 0 && kind == REG_DWORD {
            Some(value)
        } else {
            None
        }
    }

    /// Opens a key under HKCU.
    fn open(subkey: &str) -> Option<HKEY> {
        let mut key: HKEY = std::ptr::null_mut();
        let subkey_w = wide(subkey);
        // SAFETY: the output handle and the name are valid for the call.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_READ, &mut key) };
        if status == 0 {
            Some(key)
        } else {
            None
        }
    }

    let Some(root) = open(SUBKEY) else {
        return Ok(Wer::Unavailable("WER key not present".to_string()));
    };
    // SAFETY: the handle came from RegOpenKeyExW and is closed once.
    let disabled = read_dword(root, "Disabled");
    // SAFETY: same handle.
    unsafe { RegCloseKey(root) };
    if disabled == Some(1) {
        return Ok(Wer::Disabled);
    }

    let excluded = open(EXCLUDED);
    let mut still_enabled = Vec::new();
    for executable in executables {
        let name = Path::new(executable)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(executable.as_str())
            .to_string();
        let is_excluded = excluded
            .map(|key| {
                let value = read_dword(key, &name);
                // SAFETY: the handle came from RegOpenKeyExW.
                unsafe { RegCloseKey(key) };
                value == Some(1)
            })
            .unwrap_or(false);
        if !is_excluded {
            still_enabled.push(name);
        }
    }
    if still_enabled.is_empty() {
        Ok(Wer::Disabled)
    } else {
        Ok(Wer::Enabled(still_enabled))
    }
}

#[cfg(not(windows))]
fn wer_registry_state(_executables: &[String]) -> Result<Wer> {
    Ok(Wer::Unavailable("not a Windows host".to_string()))
}

/// Protects `bytes` with DPAPI of the account that runs the host (docs/15
/// §1.1: in the MVP `K` is protected with DPAPI; the TPM KEK is Phase 7).
#[cfg(windows)]
pub fn dpapi_protect(bytes: &[u8]) -> Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_PROMPTSTRUCT, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: `input` points at `bytes`, which outlives the call; `output` is
    // allocated by the API and freed below with LocalFree.
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null::<CRYPTPROTECT_PROMPTSTRUCT>(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(CrucibleError::new(ErrorCode::Crypto).with_address("dpapi_protect"));
    }
    // SAFETY: the API returned a buffer of `cbData` bytes that we own.
    let protected =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    // SAFETY: the buffer was allocated by CryptProtectData.
    unsafe { LocalFree(output.pbData.cast()) };
    Ok(protected)
}

/// Inverse of [`dpapi_protect`].
#[cfg(windows)]
pub fn dpapi_unprotect(bytes: &[u8]) -> Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_PROMPTSTRUCT, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: as in `dpapi_protect`.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null::<CRYPTPROTECT_PROMPTSTRUCT>(),
            0,
            &mut output,
        )
    };
    if ok == 0 {
        return Err(CrucibleError::new(ErrorCode::Crypto).with_address("dpapi_unprotect"));
    }
    // SAFETY: the API returned a buffer of `cbData` bytes that we own.
    let plain =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    // SAFETY: the buffer was allocated by CryptUnprotectData.
    unsafe { LocalFree(output.pbData.cast()) };
    Ok(plain)
}

#[cfg(not(windows))]
pub fn dpapi_protect(_bytes: &[u8]) -> Result<Vec<u8>> {
    Err(CrucibleError::new(ErrorCode::Crypto).with_address("dpapi_protect: not a Windows host"))
}

#[cfg(not(windows))]
pub fn dpapi_unprotect(_bytes: &[u8]) -> Result<Vec<u8>> {
    Err(CrucibleError::new(ErrorCode::Crypto).with_address("dpapi_unprotect: not a Windows host"))
}

/// Bytes from the operating system's cryptographic random generator.
///
/// The only use in CRUCIBLE is the **creation of the installation signing
/// key**, once, on the first start of the host. No artifact, digest or decision
/// ever depends on it (D2): the key is not a data artifact.
#[cfg(windows)]
pub fn random_bytes(len: usize) -> Result<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::{
        BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    };

    let mut buffer = vec![0u8; len];
    // SAFETY: the buffer is valid for `len` bytes and the flag selects the
    // system preferred RNG, which needs no algorithm handle.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buffer.as_mut_ptr(),
            len as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(CrucibleError::new(ErrorCode::Crypto).with_address("BCryptGenRandom"));
    }
    Ok(buffer)
}

#[cfg(not(windows))]
pub fn random_bytes(_len: usize) -> Result<Vec<u8>> {
    Err(CrucibleError::new(ErrorCode::Crypto).with_address("random_bytes: not a Windows host"))
}

/// Keeps a child process from opening a console window of its own.
///
/// The host has no console when it is started by the interface or as a
/// detached process; without this flag Windows gives every console child
/// (the Python verifier, the target double, the probes) a new visible window.
pub fn no_window(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestProbes {
        synced: bool,
        bitlocker: BitLocker,
        signature: SignatureProfile,
        wer: Wer,
        free: Option<u64>,
    }

    impl Probes for TestProbes {
        fn data_root_is_synced(&self, _data_root: &str) -> bool {
            self.synced
        }
        fn bitlocker(&self, _data_root: &str) -> BitLocker {
            self.bitlocker.clone()
        }
        fn signature_profile(&self, _publisher: Option<&str>) -> SignatureProfile {
            self.signature.clone()
        }
        fn wer(&self, _executables: &[String]) -> Wer {
            self.wer.clone()
        }
        fn free_bytes(&self, _path: &str) -> Option<u64> {
            self.free
        }
    }

    fn probes() -> TestProbes {
        TestProbes {
            synced: false,
            bitlocker: BitLocker::Encrypted,
            signature: SignatureProfile::Unsigned,
            wer: Wer::Disabled,
            free: Some(1 << 40),
        }
    }

    #[test]
    fn volume_letters_are_extracted() {
        assert_eq!(volume_of(r"C:\CRUCIBLE-data"), Some("C:".to_string()));
        assert_eq!(volume_of("d:/data"), Some("D:".to_string()));
        assert_eq!(volume_of("/mnt/data"), None);
    }

    #[test]
    fn textual_sync_detection() {
        let probes = WindowsProbes;
        assert!(!probes.data_root_is_synced(r"C:\CRUCIBLE-data"));
        assert!(probes.data_root_is_synced(r"C:\Users\j\OneDrive\data"));
        assert!(probes.data_root_is_synced(r"D:\Dropbox\data"));
    }

    #[test]
    fn without_a_publisher_the_profile_is_dev_unsigned() {
        assert_eq!(
            WindowsProbes.signature_profile(None),
            SignatureProfile::Unsigned
        );
        assert!(matches!(
            WindowsProbes.signature_profile(Some("ABC")),
            SignatureProfile::Unavailable(_)
        ));
    }

    #[test]
    fn manage_bde_state_wins_over_the_shell_property() {
        let encrypted = parse_manage_bde(true, "Fully Encrypted\n100.0%", "");
        assert_eq!(encrypted, ManageProbe::Encrypted);
        assert_eq!(
            decide_bitlocker(encrypted, Ok("3".to_string())),
            BitLocker::Encrypted
        );
        let spanish = parse_manage_bde(true, "Totalmente cifrado\n100,0%", "");
        assert_eq!(spanish, ManageProbe::Encrypted);
        let decrypted = parse_manage_bde(true, "Fully Decrypted", "");
        assert_eq!(decrypted, ManageProbe::NotEncrypted);
        assert_eq!(
            decide_bitlocker(decrypted, Ok("1".to_string())),
            BitLocker::NotEncrypted
        );
        assert_eq!(
            decide_bitlocker(parse_manage_bde(true, "nonsense", ""), Ok("1".to_string())),
            BitLocker::Unavailable("manage-bde output was not recognised".to_string())
        );
    }

    #[test]
    fn missing_privileges_falls_back_to_the_shell_property_strictly() {
        let lacks = parse_manage_bde(
            false,
            "ERROR: se deneg\u{f3} un intento. Compruebe que posee derechos administrativos",
            "",
        );
        assert_eq!(lacks, ManageProbe::LacksPrivileges);
        assert_eq!(
            decide_bitlocker(lacks.clone(), Ok("1".to_string())),
            BitLocker::Encrypted
        );
        assert!(decide_bitlocker(lacks.clone(), Ok("1".to_string()))
            .reason()
            .unwrap()
            .contains("probe="));
        for raw in ["2", "3", "5", "0", "", "junk", " 1.0 ", "5\r\n"] {
            let result = decide_bitlocker(lacks.clone(), Ok(raw.to_string()));
            assert_ne!(result, BitLocker::Encrypted, "raw {raw:?}");
            let reason = result.reason().expect("a reason is recorded");
            assert!(reason.contains("probe=shell_property"), "{reason}");
            assert!(reason.contains("raw="), "{reason}");
        }
        let empty = decide_bitlocker(lacks.clone(), Ok(String::new()));
        assert!(empty.reason().unwrap().contains("raw=<empty>"));
        let error = decide_bitlocker(lacks, Err("timed out after 10 seconds".to_string()));
        let reason = error.reason().expect("a reason is recorded");
        assert!(reason.contains("probe=shell_property"), "{reason}");
        assert!(reason.contains("timed out"), "{reason}");

        // A failure that does not name privileges never falls back.
        let other = parse_manage_bde(false, "some other failure", "");
        assert!(matches!(other, ManageProbe::Other(_)));
        assert!(matches!(
            decide_bitlocker(other, Ok("1".to_string())),
            BitLocker::Unavailable(_)
        ));
    }

    #[test]
    fn the_shell_probe_command_validates_the_volume() {
        let script = shell_property_script("C:").unwrap();
        assert!(script.contains("NameSpace('C:')"));
        assert!(script.contains("System.Volume.BitLockerProtection"));
        assert!(shell_property_script("C:\\data").is_none());
        assert!(shell_property_script("").is_none());
        assert!(shell_property_script("1:").is_none());
        assert!(shell_property_script("CC:").is_none());
    }

    #[test]
    fn outcomes_have_textual_forms() {
        assert_eq!(BitLocker::Encrypted.as_str(), "ENCRYPTED");
        assert_eq!(BitLocker::NotEncrypted.as_str(), "NOT_ENCRYPTED");
        assert_eq!(BitLocker::Unavailable("x".into()).as_str(), "UNAVAILABLE");
        assert_eq!(Wer::Disabled.as_str(), "DISABLED");
        assert_eq!(SignatureProfile::Unsigned.as_str(), "DEV_UNSIGNED");
    }

    #[test]
    fn the_trait_is_object_safe_and_usable() {
        let boxed: Box<dyn Probes> = Box::new(probes());
        assert!(!boxed.data_root_is_synced("C:/x"));
        assert_eq!(boxed.bitlocker("C:/x"), BitLocker::Encrypted);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_for_the_current_account() {
        let secret = b"crucible project key material";
        let protected = dpapi_protect(secret).unwrap();
        assert_ne!(protected, secret.to_vec());
        let plain = dpapi_unprotect(&protected).unwrap();
        assert_eq!(plain, secret.to_vec());
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_refuses_foreign_data() {
        assert!(dpapi_unprotect(b"not protected data").is_err());
    }
}
