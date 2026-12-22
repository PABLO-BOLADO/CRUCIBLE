//! Installation layout of a portable bundle and the paths derived from it.
//!
//! A bundle is a folder whose root is the parent of `bin\`:
//!
//! ```text
//! <bundle>\bin\<exe>                  the compiled executables
//! <bundle>\config\crucible.toml       the configuration
//! <bundle>\runtime\python\python.exe  the embedded Python interpreter (optional)
//! <bundle>\share\verifier-py          Auditor 2 (`crucible_verifier`)
//! <bundle>\share\vaultsim             the simulated target (demo only)
//! ```
//!
//! The functions here are pure: they take the executable's directory and an
//! injected `exists` check, so they are tested without a filesystem and the
//! behaviour of a development checkout is kept as the last fallback.

use std::path::{Path, PathBuf};

/// Configuration candidates under an installation or a development checkout,
/// in the order the host tries them.
///
/// `<exe dir>\..\config\crucible.toml` is the bundle layout; the candidates
/// with `..\..` are the repository layout (`target\debug\crucible-engine.exe`).
pub fn config_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    vec![
        exe_dir.join("config").join("crucible.toml"),
        exe_dir.join("..").join("config").join("crucible.toml"),
        exe_dir
            .join("..")
            .join("..")
            .join("config")
            .join("crucible.toml"),
        exe_dir
            .join("..")
            .join("..")
            .join("..")
            .join("config")
            .join("crucible.toml"),
    ]
}

/// The first configuration candidate that exists.
pub fn find_config(exe_dir: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    config_candidates(exe_dir)
        .into_iter()
        .find(|path| exists(path))
}

/// Opens the application log, creating its parent directory first.
///
/// A fresh data root has no `logs\app\` directory; without `create_dir_all`
/// the host could never write its first line and the failure was silent.
pub fn open_log_file(path: &Path) -> std::io::Result<std::fs::File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

/// The interpreter of the embedded Python runtime of a bundle, when present.
pub fn installed_python(exe_dir: &Path) -> PathBuf {
    exe_dir
        .join("..")
        .join("runtime")
        .join("python")
        .join("python.exe")
}

/// The `verifier-py` package directory of a bundle, when present.
pub fn installed_verifier_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join("..").join("share").join("verifier-py")
}

/// Resolves Auditor 2's interpreter and package directory.
///
/// Order: (a) the environment variables, (b) the installation layout when the
/// files exist, (c) the previous development behaviour: no explicit
/// interpreter (`python` on `PATH`) and the repository's `verifier-py`.
pub fn resolve_verifier(
    env_python: Option<String>,
    env_module_path: Option<PathBuf>,
    exe_dir: Option<&Path>,
    exists: &dyn Fn(&Path) -> bool,
) -> (Option<String>, Option<PathBuf>) {
    let python = match env_python {
        Some(value) => Some(value),
        None => exe_dir.and_then(|directory| {
            let candidate = installed_python(directory);
            exists(&candidate).then(|| candidate.to_string_lossy().to_string())
        }),
    };
    let module_path = match env_module_path {
        Some(value) => Some(value),
        None => exe_dir.and_then(|directory| {
            let candidate = installed_verifier_dir(directory);
            exists(&candidate).then_some(candidate)
        }),
    };
    (python, module_path)
}

/// Expands `%NAME%` references with `lookup`, the way a Windows shell does.
///
/// `%%` is a literal `%`. A reference to a variable that is not set, or a `%`
/// with no closing `%`, is an error naming the variable: a portable
/// configuration that silently kept `%LOCALAPPDATA%` as a folder name would
/// create a data root called `%LOCALAPPDATA%` next to the executable.
pub fn expand_env_vars(
    text: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> std::result::Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            return Err(format!("unterminated %{after}"));
        };
        let name = &after[..end];
        if name.is_empty() {
            out.push('%');
        } else {
            match lookup(name) {
                Some(value) if !value.is_empty() => out.push_str(&value),
                _ => return Err(format!("environment variable {name} is not set")),
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Removes `.` and `..` components without touching the filesystem, so two
/// spellings of one folder compare equal in `project::same_path`.
pub fn normalize_lexically(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped =
                    matches!(out.components().next_back(), Some(Component::Normal(_))) && out.pop();
                if !popped && !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolves a configured path: environment references are expanded and a
/// relative result is taken from the configuration file's own folder, which
/// is what makes an unzipped bundle work from any location (portable
/// contract, points a and b).
pub fn resolve_config_path(
    raw: &str,
    config_dir: &Path,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> std::result::Result<PathBuf, String> {
    let expanded = expand_env_vars(raw, lookup)?;
    let path = PathBuf::from(&expanded);
    let joined = if path.is_absolute() {
        path
    } else {
        config_dir.join(path)
    };
    Ok(normalize_lexically(&joined))
}

/// Rewrites the paths of a configuration read from `config_path` to the
/// absolute paths they name, using the process environment: `[runtime].data_root`,
/// `[source].path` and, for `File` identities, `dsn`, `extra.cde_file` and
/// `extra.sds_dir`. The `[study]` paths are already resolved against the
/// configuration file where they are used (`gates::resolve`).
pub fn resolve_runtime_paths(
    config: &mut crucible_core::config::Config,
    config_path: &Path,
) -> std::result::Result<(), String> {
    let absolute = std::path::absolute(config_path)
        .map_err(|_| format!("cannot resolve {}", config_path.display()))?;
    let config_dir = absolute.parent().unwrap_or(Path::new("."));
    let lookup = |name: &str| std::env::var(name).ok();
    resolve_paths_with(config, config_dir, &lookup)
}

/// [`resolve_runtime_paths`] with an injected folder and environment.
pub fn resolve_paths_with(
    config: &mut crucible_core::config::Config,
    config_dir: &Path,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> std::result::Result<(), String> {
    let resolve = |raw: &str, field: &str| -> std::result::Result<String, String> {
        resolve_config_path(raw, config_dir, lookup)
            .map(|path| path.to_string_lossy().into_owned())
            .map_err(|err| format!("{field}: {err}"))
    };
    config.runtime.data_root = resolve(&config.runtime.data_root, "data_root")?;
    if let Some(path) = config.source.path.as_deref() {
        config.source.path = Some(resolve(path, "[source].path")?);
    }
    if let Some(project) = config.project.as_mut() {
        let identities =
            std::iter::once(&mut project.identity_prod).chain(project.identity_test.as_mut());
        for identity in identities {
            if identity.kind != crucible_core::contract::IdentityKind::File {
                continue;
            }
            if let Some(dsn) = identity.dsn.as_deref() {
                if !dsn.contains("://") {
                    identity.dsn = Some(resolve(dsn, "identity dsn")?);
                }
            }
            for key in ["cde_file", "sds_dir"] {
                if let Some(value) = identity.extra.get(key).cloned() {
                    identity
                        .extra
                        .insert(key.to_string(), resolve(&value, key)?);
                }
            }
        }
    }
    Ok(())
}

/// The `roles.toml` written on first start: the account that started the
/// host holds the four roles. It is a one-account installation, declared as
/// such in the file; a second account is added with `roles.change` before
/// real use, and the close act records when one account signed both roles.
pub fn first_start_roles_text(sid: &str) -> String {
    format!(
        "# Written by the engine host on first start (portable contract, point d).\n\
         # The account that started the host holds every role: a one-account\n\
         # installation. Add a second account with roles.change before real use;\n\
         # the close act records when one account signed both roles.\n\
         schema = \"{schema}\"\n\
         \n\
         [[actor]]\n\
         sid = \"{sid}\"\n\
         roles = [\"Operator\", \"Supervisor\", \"Auditor\", \"Release\"]\n",
        schema = crate::auth::ROLES_SCHEMA,
    )
}

/// Writes `<data_root>\config\roles.toml` for `sid` when it does not exist.
/// It returns whether the file was written; an existing file is never
/// touched, so this cannot widen the roles of an installation in use.
pub fn ensure_first_start_roles(data_root: &Path, sid: &str) -> std::io::Result<bool> {
    use std::io::Write;
    let directory = data_root.join("config");
    std::fs::create_dir_all(&directory)?;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(directory.join("roles.toml"));
    match file {
        Ok(mut file) => {
            file.write_all(first_start_roles_text(sid).as_bytes())?;
            file.sync_all()?;
            Ok(true)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "LOCALAPPDATA" => Some(r"C:\Users\someone\AppData\Local".to_string()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn environment_references_are_expanded() {
        assert_eq!(
            expand_env_vars(r"%LOCALAPPDATA%\CRUCIBLE\data", &env).unwrap(),
            r"C:\Users\someone\AppData\Local\CRUCIBLE\data"
        );
        assert_eq!(expand_env_vars("100%% done", &env).unwrap(), "100% done");
        assert_eq!(expand_env_vars(r"C:\plain", &env).unwrap(), r"C:\plain");
    }

    #[test]
    fn a_missing_empty_or_unterminated_reference_is_an_error() {
        assert!(expand_env_vars(r"%NOPE%\x", &env)
            .unwrap_err()
            .contains("NOPE"));
        assert!(expand_env_vars(r"%EMPTY%\x", &env).is_err());
        assert!(expand_env_vars(r"%LOCALAPPDATA\x", &env).is_err());
    }

    #[test]
    fn a_relative_data_root_is_taken_from_the_config_folder() {
        let dir = Path::new(r"D:\CRUCIBLE\config");
        assert_eq!(
            resolve_config_path(r"..\data", dir, &env).unwrap(),
            PathBuf::from(r"D:\CRUCIBLE\data")
        );
        assert_eq!(
            resolve_config_path(r".\data", dir, &env).unwrap(),
            PathBuf::from(r"D:\CRUCIBLE\config\data")
        );
    }

    #[test]
    fn an_absolute_or_expanded_data_root_ignores_the_config_folder() {
        let dir = Path::new(r"D:\CRUCIBLE\config");
        assert_eq!(
            resolve_config_path(r"C:\CRUCIBLE-data", dir, &env).unwrap(),
            PathBuf::from(r"C:\CRUCIBLE-data")
        );
        assert_eq!(
            resolve_config_path(r"%LOCALAPPDATA%\CRUCIBLE\data", dir, &env).unwrap(),
            PathBuf::from(r"C:\Users\someone\AppData\Local\CRUCIBLE\data")
        );
    }

    #[test]
    fn the_portable_config_paths_are_resolved_together() {
        let mut config = crucible_core::config::Config::default();
        config.runtime.data_root = r"%LOCALAPPDATA%\CRUCIBLE\data".to_string();
        config.source.path = Some(r"..\demo\study\source".to_string());
        resolve_paths_with(&mut config, Path::new(r"D:\CRUCIBLE\config"), &env).unwrap();
        assert_eq!(
            config.runtime.data_root,
            r"C:\Users\someone\AppData\Local\CRUCIBLE\data"
        );
        assert_eq!(
            config.source.path.as_deref(),
            Some(r"D:\CRUCIBLE\demo\study\source")
        );
        config.source.path = Some(r"%NOPE%\x".to_string());
        let err = resolve_paths_with(&mut config, Path::new(r"D:\c"), &env).unwrap_err();
        assert!(err.starts_with("[source].path"));
    }

    #[test]
    fn first_start_roles_parse_and_are_written_only_once() {
        let roles =
            crate::auth::Roles::from_toml(&first_start_roles_text("S-1-5-21-1-1001")).unwrap();
        assert_eq!(roles.roles_of("S-1-5-21-1-1001").len(), 4);

        let root =
            std::env::temp_dir().join(format!("crucible-first-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(ensure_first_start_roles(&root, "S-1-5-21-1-1001").unwrap());
        std::fs::write(root.join("config").join("roles.toml"), "kept").unwrap();
        assert!(!ensure_first_start_roles(&root, "S-1-5-21-1-1002").unwrap());
        assert_eq!(
            std::fs::read_to_string(root.join("config").join("roles.toml")).unwrap(),
            "kept"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parent_components_never_climb_above_the_root() {
        assert_eq!(
            normalize_lexically(Path::new(r"C:\a\..\..\b")),
            PathBuf::from(r"C:\b")
        );
    }

    #[test]
    fn opening_the_log_creates_its_parent_directory_and_appends() {
        let root =
            std::env::temp_dir().join(format!("crucible-install-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join("logs").join("app").join("engine.log");
        let mut file = open_log_file(&path).expect("the log opens");
        use std::io::Write;
        writeln!(file, "first").unwrap();
        drop(file);
        let mut file = open_log_file(&path).expect("the log reopens");
        writeln!(file, "second").unwrap();
        drop(file);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "first\nsecond\n");
        let _ = std::fs::remove_dir_all(&root);

        // A parent that is a file cannot be created: the call fails visibly.
        let bad_root =
            std::env::temp_dir().join(format!("crucible-install-log-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bad_root);
        std::fs::create_dir_all(&bad_root).unwrap();
        let blocker = bad_root.join("logs");
        std::fs::write(&blocker, b"not a directory").unwrap();
        assert!(open_log_file(&blocker.join("app").join("engine.log")).is_err());
        let _ = std::fs::remove_dir_all(&bad_root);
    }

    #[test]
    fn the_bundle_config_candidate_comes_before_the_development_ones() {
        let exe_dir = Path::new(r"C:\bundle\bin");
        let candidates = config_candidates(exe_dir);
        assert_eq!(
            candidates[0],
            Path::new(r"C:\bundle\bin\config\crucible.toml")
        );
        assert_eq!(
            candidates[1],
            Path::new(r"C:\bundle\bin\..\config\crucible.toml")
        );
        assert_eq!(
            candidates[2],
            Path::new(r"C:\bundle\bin\..\..\config\crucible.toml")
        );
        assert_eq!(
            candidates[3],
            Path::new(r"C:\bundle\bin\..\..\..\config\crucible.toml")
        );
        let found = find_config(exe_dir, &|path| {
            path == Path::new(r"C:\bundle\bin\..\config\crucible.toml")
        });
        assert_eq!(
            found,
            Some(Path::new(r"C:\bundle\bin\..\config\crucible.toml").to_path_buf())
        );
        assert_eq!(find_config(exe_dir, &|_| false), None);
    }

    #[test]
    fn verifier_environment_variables_win_over_the_installation() {
        let exe_dir = Path::new(r"C:\bundle\bin");
        let (python, module) = resolve_verifier(
            Some(r"C:\custom\python.exe".to_string()),
            Some(PathBuf::from(r"C:\custom\verifier-py")),
            Some(exe_dir),
            &|_| true,
        );
        assert_eq!(python.as_deref(), Some(r"C:\custom\python.exe"));
        assert_eq!(module, Some(PathBuf::from(r"C:\custom\verifier-py")));
    }

    #[test]
    fn the_installation_layout_is_used_when_its_files_exist() {
        let exe_dir = Path::new(r"C:\bundle\bin");
        let python_path = Path::new(r"C:\bundle\bin\..\runtime\python\python.exe").to_path_buf();
        let verifier_path = Path::new(r"C:\bundle\bin\..\share\verifier-py").to_path_buf();
        let (python, module) = resolve_verifier(None, None, Some(exe_dir), &|path| {
            path == python_path || path == verifier_path
        });
        assert_eq!(
            python.as_deref(),
            Some(r"C:\bundle\bin\..\runtime\python\python.exe")
        );
        assert_eq!(module, Some(verifier_path));
    }

    #[test]
    fn without_environment_or_installation_the_development_fallback_stays() {
        let exe_dir = Path::new(r"C:\checkout\target\debug");
        let (python, module) = resolve_verifier(None, None, Some(exe_dir), &|_| false);
        assert_eq!(python, None);
        assert_eq!(module, None);
        let inputs = crate::auditor2::AuditorInputs {
            config_path: PathBuf::new(),
            run_dir: PathBuf::new(),
            extract_dir: PathBuf::new(),
            design_path: PathBuf::new(),
            design_changes: None,
            applied_path: PathBuf::new(),
            python,
            module_path: module,
        };
        assert_eq!(inputs.interpreter(), "python");
        assert_eq!(
            inputs.module_path(),
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("verifier-py")
        );
    }
}
