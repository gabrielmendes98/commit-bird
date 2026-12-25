//! Verify the effective Git destinations of a reviewed ticket branch.
//! Never retain, log or echo a raw URL. It can contain credentials.
use super::{Cancel, Command, Git, GitError, GitHubAccess};
use commit_bird_core::workbench::sessions::SessionTree;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Https,
    Ssh,
    LocalFixture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GitHubOrigin {
    fetch: Transport,
    push: Transport,
}

fn destination(url: &str, repository: &str) -> Option<Transport> {
    let url = url.to_ascii_lowercase();
    let (path, transport) = if let Some(path) = url.strip_prefix("https://github.com/").or_else(|| url.strip_prefix("https://github.com:443/")) {
        (path, Transport::Https)
    } else {
        let path = url.strip_prefix("git@github.com:")
            .or_else(|| url.strip_prefix("ssh://git@github.com/"))
            .or_else(|| url.strip_prefix("ssh://git@github.com:22/"))?;
        (path, Transport::Ssh)
    };
    let path = path.strip_suffix('/').unwrap_or(path);
    let full = path.strip_suffix(".git").unwrap_or(path);
    full.eq_ignore_ascii_case(repository).then_some(transport)
}

fn refused() -> GitError {
    GitError::Refused { message: "Check the fetch and push URLs for origin. Each must point only to the GitHub repository shown in the draft. Reopen the draft after correcting it.".into() }
}

impl Git {
    /// Ask Git to expand insteadOf, pushInsteadOf and pushurl, including
    /// additional destinations that a regular push to origin would update.
    pub fn github_origin(&self, tree: &SessionTree, cancel: &Cancel) -> Result<GitHubOrigin, GitError> {
        let repo = tree.github.as_deref().ok_or_else(refused)?;
        let read = |push| {
            let result = self.start(&Command::OriginUrls { push }, Some(&tree.path), None, cancel)?;
            let text = std::str::from_utf8(&result.stdout).map_err(|_| refused())?;
            let mut lines = text.lines();
            let url = lines.next().ok_or_else(refused)?;
            if !result.success || result.cut || lines.next().is_some() {
                return Err(refused());
            }
            // The isolated Git labs use real local bare repos, never the
            // person's configuration. Accept only their two fixture layouts.
            if !self.env.is_empty() && let (Some(parent), Some((_, name))) = (tree.original.parent(), repo.split_once('/')) {
                let file = format!("{name}.git");
                if [parent.join(&file), parent.join("remotes").join(file)].iter().any(|target| target == Path::new(url)) {
                    return Ok(Transport::LocalFixture);
                }
            }
            destination(url, repo).ok_or_else(refused)
        };
        Ok(GitHubOrigin { fetch: read(false)?, push: read(true)? })
    }
}

impl GitHubOrigin {
    pub fn push_uses_ssh(self) -> bool {
        self.push == Transport::Ssh
    }

    pub fn recheck(self, git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<(), GitError> {
        if git.github_origin(tree, cancel)? == self { Ok(()) } else { Err(refused()) }
    }

    pub fn fetch_access(self, access: &GitHubAccess) -> Option<&GitHubAccess> {
        (self.fetch == Transport::Https).then_some(access)
    }

    pub(super) fn push_access(self, access: &GitHubAccess) -> Option<&GitHubAccess> {
        (self.push == Transport::Https).then_some(access)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exact_destination_and_credential_source_matter() {
        for url in ["https://github.com/Acme/web.git", "HTTPS://github.COM:443/acme/web/"] {
            assert_eq!(destination(url, "acme/Web"), Some(Transport::Https));
        }
        for url in ["git@github.com:acme/web.git", "ssh://git@github.com:22/acme/web"] {
            assert_eq!(destination(url, "Acme/web"), Some(Transport::Ssh));
        }
        for url in [
            "https://github.com/other/web.git", "https://github.com/acme/web-2", "https://github.com/Acme/Web.git?x",
            "https://user@github.com/acme/web", "https://github.com@example.invalid/acme/web", "https://github.com:80/acme/web",
            "http://github.com/acme/web", "ssh://user@github.com/acme/web", "git@github.com:acme/web.git/other",
        ] {
            assert_eq!(destination(url, "acme/web"), None);
        }
    }
}
