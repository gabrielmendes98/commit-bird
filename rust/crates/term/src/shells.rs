//! The shells of this PC. Looks at files, starts nothing.

use std::ffi::OsString;
use std::path::PathBuf;

/// A shell that can be started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    /// Stable, to store in settings: `powershell`, `pwsh`, `cmd`, `git-bash`; on other
    /// systems `shell` (the person's `$SHELL`), `bash`, `zsh`.
    pub id: &'static str,
    /// For people: "Windows PowerShell".
    pub name: String,
    pub program: PathBuf,
}

/// The variables a search reads. Given as a function so that tests do not change the
/// environment of the process.
pub(crate) type Lookup<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// Every shell found on this PC, the usual default first. Windows PowerShell, PowerShell 7,
/// Command Prompt and Git Bash on Windows; `$SHELL`, bash and zsh elsewhere. The `bash.exe`
/// of WSL is never listed.
pub fn shells() -> Vec<Shell> {
    find_shells(&|name| std::env::var_os(name))
}

/// The absolute folders of PATH. A relative entry would depend on the current folder.
pub(crate) fn path_folders(env: Lookup) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return commit_bird_core::paths::macos_command_folders(env("PATH"), env("HOME"));
    #[cfg(not(target_os = "macos"))]
    env("PATH").map(|path| std::env::split_paths(&path).filter(|p| p.is_absolute()).collect()).unwrap_or_default()
}

#[cfg(windows)]
fn find_shells(env: Lookup) -> Vec<Shell> {
    let mut shells = Vec::new();
    let mut add = |id, name: &str, program: Option<PathBuf>| {
        if let Some(program) = program {
            shells.push(Shell { id, name: name.into(), program });
        }
    };
    let system = env("SystemRoot").map(|root| PathBuf::from(root).join("System32"));
    let file = |path: PathBuf| path.is_file().then_some(path);
    add(
        "powershell",
        "Windows PowerShell",
        system.as_ref().and_then(|s| file(s.join("WindowsPowerShell").join("v1.0").join("powershell.exe"))),
    );
    add("pwsh", "PowerShell 7", find_pwsh(env));
    add("cmd", "Command Prompt", system.as_ref().and_then(|s| file(s.join("cmd.exe"))));
    add("git-bash", "Git Bash", find_git_bash(env));
    shells
}

#[cfg(windows)]
fn find_pwsh(env: Lookup) -> Option<PathBuf> {
    let installed = ["ProgramFiles", "ProgramW6432"]
        .into_iter()
        .filter_map(env)
        .map(|base| PathBuf::from(base).join("PowerShell").join("7"));
    path_folders(env).into_iter().chain(installed).map(|folder| folder.join("pwsh.exe")).find(|p| p.is_file())
}

/// Git Bash is the `bin\bash.exe` of the folder git itself is in. A `bash.exe` from PATH is
/// not used: the one in System32 starts WSL.
#[cfg(windows)]
fn find_git_bash(env: Lookup) -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for folder in path_folders(env).into_iter().filter(|folder| folder.join("git.exe").is_file()) {
        // `Git\cmd`, `Git\bin` or `Git\mingw64\bin`.
        roots.extend(folder.ancestors().skip(1).take(2).map(PathBuf::from));
    }
    for (variable, sub) in [("ProgramFiles", "Git"), ("ProgramFiles(x86)", "Git"), ("LOCALAPPDATA", "Programs\\Git")] {
        roots.extend(env(variable).map(|base| PathBuf::from(base).join(sub)));
    }
    roots
        .into_iter()
        .filter(|root| root.join("usr").join("bin").join("bash.exe").is_file())
        .map(|root| root.join("bin").join("bash.exe"))
        .find(|bash| bash.is_file())
}

#[cfg(not(windows))]
fn find_shells(env: Lookup) -> Vec<Shell> {
    let folders: Vec<PathBuf> =
        path_folders(env).into_iter().chain(["/bin".into(), "/usr/bin".into(), "/usr/local/bin".into()]).collect();
    let find = |name: &str| folders.iter().map(|folder| folder.join(name)).find(|p| p.is_file());
    let mut shells: Vec<Shell> = Vec::new();
    // Only offer shells whose launch arguments we implement. The user's login shell is
    // normally zsh on macOS, with bash still available as a fallback.
    if let Some(own) = env("SHELL").map(PathBuf::from).filter(|p| p.is_absolute() && p.is_file()
        && (!cfg!(target_os = "macos") || p.file_name().is_some_and(|name| name == "bash" || name == "zsh"))) {
        let name = own.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        shells.push(Shell { id: "shell", name, program: own });
    }
    for id in ["bash", "zsh"] {
        if let Some(program) = find(id)
            && !shells.iter().any(|s| s.program == program)
        {
            shells.push(Shell { id, name: id.into(), program });
        }
    }
    shells
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::Path;

    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not run").unwrap();
    }

    fn ids(found: &[Shell]) -> Vec<&'static str> {
        found.iter().map(|s| s.id).collect()
    }

    #[test]
    fn finds_shells_by_looking_at_files_and_never_the_bash_of_wsl() {
        let root = tempfile::tempdir().unwrap();
        let (windows, git) = (root.path().join("Windows"), root.path().join("Apps & more").join("Git"));
        let system = windows.join("System32");
        let path = std::env::join_paths([system.clone(), PathBuf::from("."), git.join("cmd")]).unwrap();
        let env = |name: &str| match name {
            "SystemRoot" => Some(windows.clone().into_os_string()),
            "PATH" => Some(path.clone()),
            _ => None,
        };
        assert_eq!(find_shells(&env), []);
        touch(&system.join("bash.exe"));
        touch(&system.join("cmd.exe"));
        touch(&git.join("cmd").join("git.exe"));
        touch(&git.join("bin").join("bash.exe"));
        // Without its own bash below `usr` it is no Git for Windows.
        assert_eq!(ids(&find_shells(&env)), ["cmd"]);
        touch(&git.join("usr").join("bin").join("bash.exe"));
        touch(&system.join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
        let found = find_shells(&env);
        assert_eq!(ids(&found), ["powershell", "cmd", "git-bash"]);
        assert_eq!(found[2].program, git.join("bin").join("bash.exe"));
        // git.exe of `mingw64\bin` leads to the same one, and pwsh counts when it is there.
        touch(&git.join("mingw64").join("bin").join("git.exe"));
        touch(&root.path().join("ps").join("pwsh.exe"));
        let path = std::env::join_paths([git.join("mingw64").join("bin"), root.path().join("ps")]).unwrap();
        let env = |name: &str| (name == "PATH").then(|| path.clone());
        let found = find_shells(&env);
        assert_eq!(ids(&found), ["pwsh", "git-bash"]);
        assert_eq!(found[1].program, git.join("bin").join("bash.exe"));
    }
}
