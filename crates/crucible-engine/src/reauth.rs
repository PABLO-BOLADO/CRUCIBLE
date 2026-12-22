//! Re-authentication at signature time (docs/14 §1.3, docs/03 §12.3, H-198).
//!
//! An act of the **reauth** list is accepted only after a fresh Windows
//! authentication **verified by the host**:
//!
//! 1. The client asks `auth.begin` for the method and parameters it is about to
//!    send. The host keeps a session bound to the caller's SID, the method and
//!    the digest of the parameters, valid for [`SESSION_TTL`].
//! 2. The client prompts for the person's Windows credentials
//!    ([`prompt_credentials`]) and runs an SSPI **Negotiate** exchange with the
//!    host through `auth.step`. The password never travels in a message and the
//!    host never sees it: only SSPI tokens do.
//! 3. When the exchange completes, the host reads the SID of the authenticated
//!    logon and accepts the session only if it is **the same SID** as the pipe
//!    caller.
//! 4. The act carries `"reauth": "<auth_id>"`. The host consumes the session
//!    once, for that method and those parameters only.
//!
//! A check done by the client alone could be skipped by any program running as
//! the user; here the client only supplies tokens, and the decision is the
//! host's. What this is **not**: a personal signature key. Whoever knows a
//! person's password can act as that person (docs/14 §1.3, declared limitation).

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_core::taxonomy::ReasonCode;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long a session waits for its act.
pub const SESSION_TTL: Duration = Duration::from_secs(300);

/// The SSPI package of the exchange.
pub const PACKAGE: &str = "Negotiate";

/// The methods whose act needs re-authentication: the acts of the capabilities
/// of the **reauth** column of docs/03 §12.3 (decisions, sign-offs, the
/// cutover declaration, the close and the purge). Reads never need it.
pub const METHODS: &[&str] = &[
    "plan.declare",
    "policy.decide",
    "amendment.apply",
    "row.decide",
    "column.decide",
    "design_change.approve",
    "gate.signoff1",
    "gate.signoff2",
    "gate.cutover",
    "gate.close",
    "project.close",
    "purge.execute",
    "purge",
];

/// `true` when `method` needs re-authentication.
pub fn required(method: &str) -> bool {
    METHODS.contains(&method)
}

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed)
        .with_reason(ReasonCode::CapabilityDenied)
        .with_address(format!("reauth: {what}"))
}

/// The digest the session binds: the parameters of the act without the
/// `reauth` field, canonical (JCS).
pub fn params_digest(params: &Value) -> Result<String> {
    let mut bound = params.clone();
    if let Some(object) = bound.as_object_mut() {
        object.remove("reauth");
    }
    let bytes = crucible_core::jcs::jcs(&bound)
        .map_err(|_| refused("the parameters cannot be canonicalised"))?;
    Ok(Hash::of(&bytes).to_b3())
}

/// What the host records with the act a session authorised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    /// The session.
    pub auth_id: String,
    /// The SSPI package that authenticated the person.
    pub package: String,
    /// The SID SSPI authenticated (equal to the caller's).
    pub sid: String,
}

impl Verified {
    /// The `reauth` field of the events of the act.
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "auth_id": self.auth_id,
            "method": format!("sspi/{}", self.package),
            "sid": self.sid,
        })
    }
}

struct Session {
    caller_sid: String,
    method: String,
    digest: String,
    started: Instant,
    acceptor: Option<Acceptor>,
    verified: Option<Verified>,
}

/// The sessions of the host.
#[derive(Default)]
pub struct Sessions {
    next: u64,
    open: BTreeMap<String, Session>,
}

impl std::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sessions")
            .field("open", &self.open.len())
            .finish()
    }
}

/// The answer of one step of the exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepAnswer {
    /// The token to send back to the client, if any.
    pub token: Vec<u8>,
    /// `true` once the host has verified the person.
    pub done: bool,
}

impl Sessions {
    fn expire(&mut self) {
        self.open
            .retain(|_, session| session.started.elapsed() < SESSION_TTL);
    }

    /// Opens a session for an act of `method` with `params`.
    pub fn begin(&mut self, caller_sid: &str, method: &str, params: &Value) -> Result<String> {
        if !required(method) {
            return Err(CrucibleError::new(ErrorCode::InvalidArgument)
                .with_address(format!("reauth: {method} does not need re-authentication")));
        }
        self.expire();
        self.next += 1;
        let nonce = Hash::of(
            format!(
                "{}|{}|{}|{:?}",
                self.next,
                std::process::id(),
                caller_sid,
                std::time::SystemTime::now()
            )
            .as_bytes(),
        )
        .to_b3();
        let auth_id = format!("auth_{}", &nonce[nonce.len().saturating_sub(24)..]);
        self.open.insert(
            auth_id.clone(),
            Session {
                caller_sid: caller_sid.to_string(),
                method: method.to_string(),
                digest: params_digest(params)?,
                started: Instant::now(),
                acceptor: None,
                verified: None,
            },
        );
        Ok(auth_id)
    }

    /// Feeds one client token to the exchange of a session.
    pub fn step(&mut self, caller_sid: &str, auth_id: &str, token: &[u8]) -> Result<StepAnswer> {
        self.expire();
        let session = self
            .open
            .get_mut(auth_id)
            .ok_or_else(|| refused("the session does not exist or has expired"))?;
        if session.caller_sid != caller_sid {
            return Err(refused("the session belongs to another account"));
        }
        if session.verified.is_some() {
            return Err(refused("the session is already verified"));
        }
        if session.acceptor.is_none() {
            session.acceptor = Some(Acceptor::new()?);
        }
        let acceptor = session.acceptor.as_mut().expect("set above");
        let outcome = acceptor.step(token);
        let (output, sid) = match outcome {
            Ok(value) => value,
            Err(error) => {
                // A failed exchange ends the session: the client starts again.
                self.open.remove(auth_id);
                return Err(error);
            }
        };
        let Some(sid) = sid else {
            return Ok(StepAnswer {
                token: output,
                done: false,
            });
        };
        if !sid.eq_ignore_ascii_case(caller_sid) {
            self.open.remove(auth_id);
            return Err(refused(
                "the credentials given are not those of the account that calls",
            ));
        }
        let session = self.open.get_mut(auth_id).expect("present");
        session.acceptor = None;
        session.verified = Some(Verified {
            auth_id: auth_id.to_string(),
            package: PACKAGE.to_string(),
            sid,
        });
        Ok(StepAnswer {
            token: output,
            done: true,
        })
    }

    /// Consumes the verified session an act names. Refused when the session
    /// is missing, unverified, expired, of another account, or was opened for
    /// another method or other parameters.
    pub fn consume(&mut self, caller_sid: &str, method: &str, params: &Value) -> Result<Verified> {
        self.expire();
        let auth_id = params
            .get("reauth")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                refused(&format!(
                    "{method} needs re-authentication: open a session with auth.begin"
                ))
            })?
            .to_string();
        let session = self
            .open
            .remove(&auth_id)
            .ok_or_else(|| refused("the session does not exist, has expired or was used"))?;
        if session.caller_sid != caller_sid {
            return Err(refused("the session belongs to another account"));
        }
        if session.method != method {
            return Err(refused("the session was opened for another method"));
        }
        if session.digest != params_digest(params)? {
            return Err(refused("the session was opened for other parameters"));
        }
        session
            .verified
            .ok_or_else(|| refused("the session was not verified"))
    }
}

// ---------------------------------------------------------------------------
// SSPI
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod sspi {
    use super::refused;
    use crucible_core::error::Result;
    use windows_sys::Win32::Foundation::{
        CloseHandle, LocalFree, SEC_E_OK, SEC_I_COMPLETE_AND_CONTINUE, SEC_I_COMPLETE_NEEDED,
        SEC_I_CONTINUE_NEEDED,
    };
    use windows_sys::Win32::Security::Authentication::Identity::{
        AcceptSecurityContext, AcquireCredentialsHandleW, DeleteSecurityContext, FreeContextBuffer,
        FreeCredentialsHandle, InitializeSecurityContextW, QuerySecurityContextToken, SecBuffer,
        SecBufferDesc, ASC_REQ_ALLOCATE_MEMORY, ASC_REQ_CONNECTION, ISC_REQ_ALLOCATE_MEMORY,
        ISC_REQ_CONNECTION, SECBUFFER_TOKEN, SECBUFFER_VERSION, SECPKG_CRED_INBOUND,
        SECPKG_CRED_OUTBOUND, SECURITY_NATIVE_DREP,
    };
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::Credentials::SecHandle;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_USER};
    use windows_sys::Win32::System::Rpc::{
        SEC_WINNT_AUTH_IDENTITY_UNICODE, SEC_WINNT_AUTH_IDENTITY_W,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn empty_handle() -> SecHandle {
        SecHandle {
            dwLower: 0,
            dwUpper: 0,
        }
    }

    /// Copies an output token the package allocated and frees it.
    ///
    /// # Safety
    /// `buffer` must be the output buffer of an SSPI call with
    /// `*_REQ_ALLOCATE_MEMORY`.
    unsafe fn take_output(buffer: &SecBuffer) -> Vec<u8> {
        if buffer.pvBuffer.is_null() || buffer.cbBuffer == 0 {
            return Vec::new();
        }
        // SAFETY: the package wrote `cbBuffer` bytes at `pvBuffer`.
        let bytes = unsafe {
            std::slice::from_raw_parts(buffer.pvBuffer as *const u8, buffer.cbBuffer as usize)
        }
        .to_vec();
        // SAFETY: the buffer was allocated by the package.
        unsafe { FreeContextBuffer(buffer.pvBuffer) };
        bytes
    }

    /// The host side of a Negotiate exchange.
    pub struct Acceptor {
        credentials: SecHandle,
        context: Option<SecHandle>,
    }

    // SAFETY: SSPI handles are plain values usable from any thread of the
    // process; a session is only touched under the host's mutex.
    unsafe impl Send for Acceptor {}

    impl std::fmt::Debug for Acceptor {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Acceptor")
                .field("started", &self.context.is_some())
                .finish()
        }
    }

    impl Acceptor {
        pub fn new() -> Result<Self> {
            let package = wide(super::PACKAGE);
            let mut credentials = empty_handle();
            let mut expiry: i64 = 0;
            // SAFETY: every pointer is valid for the call.
            let status = unsafe {
                AcquireCredentialsHandleW(
                    std::ptr::null(),
                    package.as_ptr(),
                    SECPKG_CRED_INBOUND,
                    std::ptr::null(),
                    std::ptr::null(),
                    None,
                    std::ptr::null(),
                    &mut credentials,
                    &mut expiry,
                )
            };
            if status != SEC_E_OK {
                return Err(refused("the host cannot acquire its Negotiate credentials"));
            }
            Ok(Acceptor {
                credentials,
                context: None,
            })
        }

        /// One step: the output token, and the SID once the exchange is
        /// complete.
        pub fn step(&mut self, input: &[u8]) -> Result<(Vec<u8>, Option<String>)> {
            let mut input_copy = input.to_vec();
            let mut in_buffer = SecBuffer {
                cbBuffer: input_copy.len() as u32,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: input_copy.as_mut_ptr().cast(),
            };
            let in_desc = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut in_buffer,
            };
            let mut out_buffer = SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: std::ptr::null_mut(),
            };
            let mut out_desc = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut out_buffer,
            };
            let mut new_context = self.context.unwrap_or_else(empty_handle);
            let mut attributes: u32 = 0;
            let mut expiry: i64 = 0;
            let previous = self
                .context
                .as_ref()
                .map_or(std::ptr::null(), |c| c as *const _);
            // SAFETY: the handles and buffers are valid for the call.
            let status = unsafe {
                AcceptSecurityContext(
                    &self.credentials,
                    previous,
                    &in_desc,
                    ASC_REQ_ALLOCATE_MEMORY | ASC_REQ_CONNECTION,
                    SECURITY_NATIVE_DREP,
                    &mut new_context,
                    &mut out_desc,
                    &mut attributes,
                    &mut expiry,
                )
            };
            // SAFETY: the output buffer is the package's.
            let output = unsafe { take_output(&out_buffer) };
            if status == SEC_I_COMPLETE_NEEDED || status == SEC_I_COMPLETE_AND_CONTINUE {
                return Err(refused("the exchange needs a step Negotiate does not use"));
            }
            if status != SEC_E_OK && status != SEC_I_CONTINUE_NEEDED {
                return Err(refused("the credentials were not accepted"));
            }
            self.context = Some(new_context);
            if status == SEC_I_CONTINUE_NEEDED {
                return Ok((output, None));
            }
            let sid = self.authenticated_sid()?;
            Ok((output, Some(sid)))
        }

        fn authenticated_sid(&self) -> Result<String> {
            let context = self
                .context
                .as_ref()
                .ok_or_else(|| refused("no security context"))?;
            let mut token: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: the context is complete; the token is closed below.
            let status = unsafe { QuerySecurityContextToken(context, &mut token) };
            if status != SEC_E_OK {
                return Err(refused(
                    "the token of the authenticated logon cannot be read",
                ));
            }
            let result = token_sid(token);
            // SAFETY: the token handle is valid.
            unsafe { CloseHandle(token) };
            result
        }
    }

    impl Drop for Acceptor {
        fn drop(&mut self) {
            // SAFETY: the handles were acquired by this value.
            unsafe {
                if let Some(context) = &self.context {
                    DeleteSecurityContext(context);
                }
                FreeCredentialsHandle(&self.credentials);
            }
        }
    }

    /// The string SID of the user of a token.
    fn token_sid(token: *mut core::ffi::c_void) -> Result<String> {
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
            return Err(refused(
                "the user of the authenticated logon cannot be read",
            ));
        }
        // SAFETY: the buffer holds a TOKEN_USER as the API wrote it.
        let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
        let mut text: *mut u16 = std::ptr::null_mut();
        // SAFETY: the SID is valid; the string is freed below.
        let ok = unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) };
        if ok == 0 {
            return Err(refused("the SID of the authenticated logon cannot be read"));
        }
        let mut sid = String::new();
        let mut cursor = text;
        // SAFETY: the string is NUL-terminated and freed once.
        unsafe {
            while *cursor != 0 {
                sid.push(char::from_u32(u32::from(*cursor)).unwrap_or(char::REPLACEMENT_CHARACTER));
                cursor = cursor.add(1);
            }
            LocalFree(text.cast());
        }
        Ok(sid)
    }

    /// The client side of a Negotiate exchange.
    pub struct Initiator {
        credentials: SecHandle,
        context: Option<SecHandle>,
        target: Vec<u16>,
    }

    // SAFETY: as for the acceptor.
    unsafe impl Send for Initiator {}

    impl std::fmt::Debug for Initiator {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Initiator")
                .field("started", &self.context.is_some())
                .finish()
        }
    }

    impl Initiator {
        /// With explicit credentials (from the prompt), or with those of the
        /// current logon when `identity` is `None` (tests only: no prompt).
        pub fn new(identity: Option<(&str, &str, &str)>) -> Result<Self> {
            let package = wide(super::PACKAGE);
            let mut credentials = empty_handle();
            let mut expiry: i64 = 0;
            let mut user;
            let mut domain;
            let mut password;
            let mut auth = None;
            if let Some((name, dom, secret)) = identity {
                user = name.encode_utf16().collect::<Vec<u16>>();
                domain = dom.encode_utf16().collect::<Vec<u16>>();
                password = secret.encode_utf16().collect::<Vec<u16>>();
                auth = Some(SEC_WINNT_AUTH_IDENTITY_W {
                    User: user.as_mut_ptr(),
                    UserLength: user.len() as u32,
                    Domain: if domain.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        domain.as_mut_ptr()
                    },
                    DomainLength: domain.len() as u32,
                    Password: password.as_mut_ptr(),
                    PasswordLength: password.len() as u32,
                    Flags: SEC_WINNT_AUTH_IDENTITY_UNICODE,
                });
            } else {
                user = Vec::new();
                domain = Vec::new();
                password = Vec::new();
            }
            let auth_ptr = auth.as_ref().map_or(std::ptr::null(), |a| {
                a as *const _ as *const core::ffi::c_void
            });
            // SAFETY: every pointer is valid for the call; the identity
            // buffers live until after it.
            let status = unsafe {
                AcquireCredentialsHandleW(
                    std::ptr::null(),
                    package.as_ptr(),
                    SECPKG_CRED_OUTBOUND,
                    std::ptr::null(),
                    auth_ptr,
                    None,
                    std::ptr::null(),
                    &mut credentials,
                    &mut expiry,
                )
            };
            // The password is wiped as soon as the package has it.
            password.iter_mut().for_each(|unit| *unit = 0);
            drop((user, domain, password));
            if status != SEC_E_OK {
                return Err(refused("the credentials cannot be used"));
            }
            Ok(Initiator {
                credentials,
                context: None,
                // A loopback exchange on the same machine: no service name,
                // so Negotiate settles on NTLM against the local authority.
                target: wide(""),
            })
        }

        /// One step: the token for the host, and whether the client side is
        /// done.
        pub fn step(&mut self, input: Option<&[u8]>) -> Result<(Vec<u8>, bool)> {
            let mut input_copy = input.map(<[u8]>::to_vec).unwrap_or_default();
            let mut in_buffer = SecBuffer {
                cbBuffer: input_copy.len() as u32,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: input_copy.as_mut_ptr().cast(),
            };
            let in_desc = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut in_buffer,
            };
            let mut out_buffer = SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: std::ptr::null_mut(),
            };
            let mut out_desc = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: &mut out_buffer,
            };
            let mut new_context = self.context.unwrap_or_else(empty_handle);
            let mut attributes: u32 = 0;
            let mut expiry: i64 = 0;
            let previous = self
                .context
                .as_ref()
                .map_or(std::ptr::null(), |c| c as *const _);
            let in_ptr = if input.is_some() {
                &in_desc as *const _
            } else {
                std::ptr::null()
            };
            // SAFETY: the handles and buffers are valid for the call.
            let status = unsafe {
                InitializeSecurityContextW(
                    &self.credentials,
                    previous,
                    self.target.as_ptr(),
                    ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_CONNECTION,
                    0,
                    SECURITY_NATIVE_DREP,
                    in_ptr,
                    0,
                    &mut new_context,
                    &mut out_desc,
                    &mut attributes,
                    &mut expiry,
                )
            };
            // SAFETY: the output buffer is the package's.
            let output = unsafe { take_output(&out_buffer) };
            if status != SEC_E_OK && status != SEC_I_CONTINUE_NEEDED {
                return Err(refused("the client side of the exchange failed"));
            }
            self.context = Some(new_context);
            Ok((output, status == SEC_E_OK))
        }
    }

    impl Drop for Initiator {
        fn drop(&mut self) {
            // SAFETY: the handles were acquired by this value.
            unsafe {
                if let Some(context) = &self.context {
                    DeleteSecurityContext(context);
                }
                FreeCredentialsHandle(&self.credentials);
            }
        }
    }

    /// Shows the Windows credential prompt and returns `(user, domain,
    /// password)`, or `None` when the person cancels.
    pub fn prompt_credentials(caption: &str, message: &str) -> Result<Option<Credentials>> {
        use windows_sys::Win32::Security::Credentials::{
            CredUIPromptForWindowsCredentialsW, CredUnPackAuthenticationBufferW,
            CREDUIWIN_ENUMERATE_CURRENT_USER, CREDUI_INFOW, CRED_PACK_PROTECTED_CREDENTIALS,
        };
        let caption_w = wide(caption);
        let message_w = wide(message);
        let info = CREDUI_INFOW {
            cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
            hwndParent: std::ptr::null_mut(),
            pszMessageText: message_w.as_ptr(),
            pszCaptionText: caption_w.as_ptr(),
            hbmBanner: std::ptr::null_mut(),
        };
        let mut package: u32 = 0;
        let mut out: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut out_size: u32 = 0;
        let mut save: windows_sys::core::BOOL = 0;
        // SAFETY: every pointer is valid; the output buffer is freed below.
        let status = unsafe {
            CredUIPromptForWindowsCredentialsW(
                &info,
                0,
                &mut package,
                std::ptr::null(),
                0,
                &mut out,
                &mut out_size,
                &mut save,
                CREDUIWIN_ENUMERATE_CURRENT_USER,
            )
        };
        const ERROR_CANCELLED: u32 = 1223;
        if status == ERROR_CANCELLED {
            return Ok(None);
        }
        if status != 0 || out.is_null() {
            return Err(refused("the credential prompt failed"));
        }
        let mut user = vec![0u16; 514];
        let mut domain = vec![0u16; 338];
        let mut password = vec![0u16; 514];
        let mut user_len = user.len() as u32;
        let mut domain_len = domain.len() as u32;
        let mut password_len = password.len() as u32;
        // SAFETY: the buffers and their lengths are valid.
        let ok = unsafe {
            CredUnPackAuthenticationBufferW(
                CRED_PACK_PROTECTED_CREDENTIALS,
                out,
                out_size,
                user.as_mut_ptr(),
                &mut user_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                password.as_mut_ptr(),
                &mut password_len,
            )
        };
        // SAFETY: the prompt's buffer is wiped and freed whatever happened.
        unsafe {
            std::ptr::write_bytes(out as *mut u8, 0, out_size as usize);
            windows_sys::Win32::System::Com::CoTaskMemFree(out);
        }
        if ok == 0 {
            password.iter_mut().for_each(|unit| *unit = 0);
            return Err(refused("the credentials of the prompt cannot be read"));
        }
        let text = |buffer: &[u16], len: u32| {
            let end = buffer[..(len as usize).min(buffer.len())]
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(len as usize);
            String::from_utf16_lossy(&buffer[..end])
        };
        let credentials = Credentials::from_parts(
            &text(&user, user_len),
            &text(&domain, domain_len),
            text(&password, password_len),
        );
        password.iter_mut().for_each(|unit| *unit = 0);
        Ok(Some(credentials))
    }

    /// Credentials typed in the prompt. The password is wiped on drop.
    pub struct Credentials {
        pub user: String,
        pub domain: String,
        password: String,
    }

    impl std::fmt::Debug for Credentials {
        /// Never prints the password.
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Credentials")
                .field("user", &self.user)
                .field("domain", &self.domain)
                .finish_non_exhaustive()
        }
    }

    impl Credentials {
        /// Splits `DOMAIN\user` when the prompt gives the domain inside the
        /// user name; a UPN (`user@domain`) is passed as it is.
        pub fn from_parts(user: &str, domain: &str, password: String) -> Self {
            let (user, domain) = match (domain.is_empty(), user.split_once('\\')) {
                (true, Some((dom, name))) => (name.to_string(), dom.to_string()),
                _ => (user.to_string(), domain.to_string()),
            };
            Credentials {
                user,
                domain,
                password,
            }
        }

        /// The initiator of these credentials.
        pub fn initiator(&self) -> Result<Initiator> {
            Initiator::new(Some((&self.user, &self.domain, &self.password)))
        }
    }

    impl Drop for Credentials {
        fn drop(&mut self) {
            // SAFETY: overwriting the bytes of the owned string with zeros
            // keeps it valid UTF-8.
            unsafe { self.password.as_bytes_mut().iter_mut().for_each(|b| *b = 0) };
        }
    }
}

#[cfg(windows)]
pub use sspi::{prompt_credentials, Acceptor, Credentials, Initiator};

/// Without Windows there is no SSPI: every exchange is refused.
#[cfg(not(windows))]
#[derive(Debug)]
pub struct Acceptor;

#[cfg(not(windows))]
impl Acceptor {
    fn new() -> Result<Self> {
        Err(refused("re-authentication needs Windows"))
    }

    fn step(&mut self, _input: &[u8]) -> Result<(Vec<u8>, Option<String>)> {
        Err(refused("re-authentication needs Windows"))
    }
}

/// Runs a whole exchange with an initiator against a step function (the host
/// over the pipe, or a host in the same process). Returns the session id.
#[cfg(windows)]
pub fn run_exchange(
    initiator: &mut Initiator,
    mut step: impl FnMut(&[u8]) -> Result<StepAnswer>,
) -> Result<()> {
    let mut input: Option<Vec<u8>> = None;
    for _ in 0..8 {
        let (token, client_done) = initiator.step(input.as_deref())?;
        if token.is_empty() && client_done {
            return Err(refused("the exchange ended without the host's verdict"));
        }
        let answer = step(&token)?;
        if answer.done {
            return Ok(());
        }
        input = Some(answer.token);
    }
    Err(refused("the exchange did not complete"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_digest_ignores_the_reauth_field_and_the_key_order() {
        let one = json!({ "project_id": "p", "run_id": "run_1", "reauth": "auth_x" });
        let two = json!({ "run_id": "run_1", "project_id": "p" });
        assert_eq!(params_digest(&one).unwrap(), params_digest(&two).unwrap());
        let other = json!({ "run_id": "run_2", "project_id": "p" });
        assert_ne!(params_digest(&two).unwrap(), params_digest(&other).unwrap());
    }

    #[test]
    fn a_method_that_needs_no_reauth_opens_no_session() {
        let mut sessions = Sessions::default();
        assert!(sessions
            .begin("S-1-5-21-1", "run.state", &json!({}))
            .is_err());
        assert!(sessions
            .begin("S-1-5-21-1", "gate.signoff1", &json!({}))
            .is_ok());
    }

    #[test]
    fn an_unverified_session_is_refused_and_consumed() {
        let mut sessions = Sessions::default();
        let params = json!({ "project_id": "p" });
        let auth_id = sessions.begin("S-1", "gate.signoff2", &params).unwrap();
        let mut act = params.clone();
        act["reauth"] = json!(auth_id);
        assert!(sessions.consume("S-1", "gate.signoff2", &act).is_err());
        // The session is gone after one use, verified or not.
        assert!(sessions.consume("S-1", "gate.signoff2", &act).is_err());
        // An act without a session is refused.
        assert!(sessions.consume("S-1", "gate.signoff2", &params).is_err());
    }

    /// A real Negotiate exchange between a client and the host side in the
    /// same process, with the credentials of the current logon (no prompt):
    /// the host verifies the SID itself, binds the session to the method and
    /// the parameters, and accepts it once.
    #[cfg(windows)]
    #[test]
    fn a_negotiate_exchange_verifies_the_callers_sid_and_binds_the_act() {
        let sid = crate::pipe::current_process_sid().unwrap();
        let mut sessions = Sessions::default();
        let params = json!({ "project_id": "p", "run_id": "run_1", "plan_hash": "b3:00" });
        let auth_id = sessions.begin(&sid, "gate.signoff1", &params).unwrap();
        let mut initiator = Initiator::new(None).unwrap();
        run_exchange(&mut initiator, |token| sessions.step(&sid, &auth_id, token)).unwrap();

        let mut act = params.clone();
        act["reauth"] = json!(auth_id);
        // Other parameters, another method or another account: refused, and
        // the session is spent.
        let mut changed = act.clone();
        changed["plan_hash"] = json!("b3:01");
        assert!(sessions.consume(&sid, "gate.signoff1", &changed).is_err());

        let auth_id = sessions.begin(&sid, "gate.signoff1", &params).unwrap();
        let mut initiator = Initiator::new(None).unwrap();
        run_exchange(&mut initiator, |token| sessions.step(&sid, &auth_id, token)).unwrap();
        act["reauth"] = json!(auth_id);
        assert!(sessions
            .consume("S-1-5-21-0-0-0-1", "gate.signoff1", &act)
            .is_err());

        let auth_id = sessions.begin(&sid, "gate.signoff1", &params).unwrap();
        let mut initiator = Initiator::new(None).unwrap();
        run_exchange(&mut initiator, |token| sessions.step(&sid, &auth_id, token)).unwrap();
        act["reauth"] = json!(auth_id);
        let verified = sessions.consume(&sid, "gate.signoff1", &act).unwrap();
        assert_eq!(verified.sid, sid);
        assert_eq!(verified.to_json()["method"], json!("sspi/Negotiate"));
        // Once only.
        assert!(sessions.consume(&sid, "gate.signoff1", &act).is_err());
    }

    /// The exchange refuses a session opened by another account than the one
    /// whose credentials complete it.
    #[cfg(windows)]
    #[test]
    fn credentials_of_another_account_than_the_caller_are_refused() {
        let sid = crate::pipe::current_process_sid().unwrap();
        let mut sessions = Sessions::default();
        let other = "S-1-5-21-0-0-0-1001";
        let auth_id = sessions
            .begin(other, "gate.signoff2", &json!({ "project_id": "p" }))
            .unwrap();
        let mut initiator = Initiator::new(None).unwrap();
        let result = run_exchange(&mut initiator, |token| {
            sessions.step(other, &auth_id, token)
        });
        assert!(result.is_err(), "the logon is {sid}, the caller {other}");
    }

    #[cfg(windows)]
    #[test]
    fn a_domain_inside_the_user_name_is_split() {
        let credentials = Credentials::from_parts("STUDY\\m.reyes", "", "x".to_string());
        assert_eq!(credentials.user, "m.reyes");
        assert_eq!(credentials.domain, "STUDY");
        let upn = Credentials::from_parts("m.reyes@study.example", "", "x".to_string());
        assert_eq!(upn.user, "m.reyes@study.example");
        assert_eq!(upn.domain, "");
    }
}
