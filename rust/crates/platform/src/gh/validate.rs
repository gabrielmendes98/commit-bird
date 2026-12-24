//! The only values that can reach the command line of the GitHub CLI. A `Login` and an
//! `ApiPath` can only be made by the checks below, so the process starter never sees a
//! free string.

use super::error::GhError;

/// A GitHub login: letters, digits, `-` and `_`, 1 to 64 characters, not starting with `-`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login(String);

impl Login {
    pub fn new(login: &str) -> Result<Self, GhError> {
        let ok = !login.is_empty()
            && login.len() <= 64
            && !login.starts_with('-')
            && login.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if ok { Ok(Self(login.to_string())) } else { Err(GhError::NotSignedIn) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A GitHub REST path with its query: `user`, `user/...`, `orgs/...`, `repos/...` or exactly
/// `users/{login}`, made of letters, digits and `._~-` between single slashes; no `..`, no
/// scheme or host, no leading `-` or `/`. The query is `key=value` pairs, values
/// percent-encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiPath(String);

const PATH_MAX: usize = 300;

fn path_ok(path: &str) -> bool {
    if path.is_empty() || path.len() > PATH_MAX || path.starts_with('-') {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    let first_ok = match segments[0] {
        "user" => true,
        "orgs" | "repos" => segments.len() > 1,
        // One person, to find the id an invitation needs. Nothing below it.
        "users" => segments.len() == 2 && Login::new(segments[1]).is_ok(),
        _ => false,
    };
    first_ok
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && *segment != "."
                && *segment != ".."
                && !segment.contains("..")
                && !segment.starts_with('-')
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
        })
}

fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl ApiPath {
    pub fn new(path: &str, query: &[(&str, &str)]) -> Result<Self, GhError> {
        if !path_ok(path) {
            return Err(GhError::NoAccess);
        }
        let mut full = path.to_string();
        for (index, (key, value)) in query.iter().enumerate() {
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                return Err(GhError::NoAccess);
            }
            full.push(if index == 0 { '?' } else { '&' });
            full.push_str(key);
            full.push('=');
            full.push_str(&encode(value));
        }
        if full.len() > 2 * PATH_MAX {
            return Err(GhError::NoAccess);
        }
        Ok(Self(full))
    }

    /// The page number of a `rel="next"` link, when the link stays on `https://api.github.com/`.
    /// Only the number is used: the path is rebuilt from the one that was checked, because
    /// GitHub may name the same list by an id (`organizations/42/repos`).
    pub fn next_page(url: &str) -> Option<u32> {
        let rest = url.strip_prefix("https://api.github.com/")?;
        let (_, query) = rest.split_once('?')?;
        let digits = query.split('&').find_map(|pair| pair.strip_prefix("page="))?;
        (!digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of an owner on GitHub: letters, digits and single `-`, 1 to 39 characters.
fn owner_ok(owner: &str) -> bool {
    !owner.is_empty()
        && owner.len() <= 39
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !owner.contains("--")
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// One GitHub organization, for an invitation to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Org(String);

impl Org {
    pub fn new(name: &str) -> Result<Self, GhError> {
        if owner_ok(name) { Ok(Self(name.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An e-mail address to invite. It only ever goes into a JSON body. Plain ASCII: one `@`, a
/// local part of 1 to 64 characters and a domain of at least two labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email(String);

impl Email {
    pub fn new(text: &str) -> Result<Self, GhError> {
        let ok = text.len() <= 254
            && text.split_once('@').is_some_and(|(local, domain)| {
                let local_ok = (1..=64).contains(&local.len())
                    && !local.starts_with('.')
                    && !local.ends_with('.')
                    && !local.contains("..")
                    && local.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~.".contains(&b));
                let label_ok = |label: &str| {
                    (1..=63).contains(&label.len())
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                };
                let labels: Vec<&str> = domain.split('.').collect();
                let last_ok = labels.last().is_some_and(|l| l.len() >= 2 && !l.bytes().all(|b| b.is_ascii_digit()));
                local_ok && labels.len() >= 2 && last_ok && labels.iter().all(|l| label_ok(l))
            });
        if ok { Ok(Self(text.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One GitHub repository `owner/name`: the only place a write of issues, labels, collaborators
/// and pull requests can go. Owner: letters, digits and single `-` (1 to 39); name: letters,
/// digits, `.`, `_`, `-` (1 to 100), not `.` or `..`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo(String);

impl Repo {
    pub fn new(full: &str) -> Result<Self, GhError> {
        let (owner, name) = full.split_once('/').ok_or(GhError::NoAccess)?;
        let name_ok = !name.is_empty()
            && name.len() <= 100
            && name != "."
            && name != ".."
            && !name.contains("..")
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if owner_ok(owner) && name_ok { Ok(Self(full.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn owner(&self) -> &str {
        self.0.split('/').next().unwrap_or("")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The branch a pull request comes from: one that the app made, `ticket-<number>` with an
/// optional `-<slug>` of lower-case letters, digits and `-`, at most 120 characters. It holds no
/// `:`, so it cannot name a branch of another repository or a fork, and never `main`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketBranch(String);

impl TicketBranch {
    pub fn new(name: &str) -> Result<Self, GhError> {
        let ok = name.len() <= 120
            && name.strip_prefix("ticket-").is_some_and(|rest| {
                let (number, slug) = rest.split_once('-').map_or((rest, None), |(number, slug)| (number, Some(slug)));
                (1..=18).contains(&number.len())
                    && !number.starts_with('0')
                    && number.bytes().all(|b| b.is_ascii_digit())
                    && slug.is_none_or(|slug| !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            });
        if ok { Ok(Self(name.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The branch a pull request goes to, by git's rules for a branch name
/// (git-scm.com/docs/git-check-ref-format). It only ever goes into a JSON body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseBranch(String);

impl BaseBranch {
    pub fn new(name: &str) -> Result<Self, GhError> {
        let ok = !name.is_empty()
            && name.len() <= 200
            && name != "@"
            && !name.starts_with(['-', '/'])
            && !name.ends_with(['/', '.'])
            && !name.contains("..")
            && !name.contains("//")
            && !name.contains("@{")
            && !name.split('/').any(|part| part.starts_with('.') || part.ends_with(".lock"))
            && !name.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\'));
        if ok { Ok(Self(name.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A full commit id: 40 (or, for SHA-256 repositories, 64) lower-case hex digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sha(String);

impl Sha {
    pub fn new(text: &str) -> Result<Self, GhError> {
        if commit_bird_core::workbench::pulls::is_sha(text) { Ok(Self(text.to_string())) } else { Err(GhError::NoAccess) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An ETag as GitHub sends it (`W/"abc"`): short, printable ASCII, no spaces or backslash. It is
/// one argument of the child, never part of a shell line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Etag(String);

impl Etag {
    pub fn new(value: &str) -> Option<Self> {
        let ok = !value.is_empty()
            && value.len() <= 120
            && value.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'\\');
        ok.then(|| Self(value.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logins() {
        for ok in ["alice", "a", "Bob-1", "user_acme", "x".repeat(64).as_str()] {
            assert!(Login::new(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", "a b", "a/b", "a;b", "a\n", "ä", "x".repeat(65).as_str(), "--user", "a=b", "a\"b"] {
            assert!(Login::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn paths() {
        for ok in ["user", "user/orgs", "user/repos", "user/memberships/orgs", "orgs/acme/repos", "repos/acme/api", "repos/acme/my.repo/issues/3", "orgs/a-b/members", "users/dave", "users/Dave-1_x"] {
            assert!(ApiPath::new(ok, &[]).is_ok(), "{ok}");
        }
        for bad in [
            "", "/user", "user/", "users", "users/", "users/x/repos", "users/x/y", "users/x.y", "users/a~b", "users/-x", "users/../orgs", "usersx", "users//x", "users/x?y", "orgs", "repos", "-user", "user/-x", "graphql", "../user", "user/../x", "repos/a/..", "repos/a/b..c",
            "https://evil.com/user", "//evil.com/user", "user//x", "user?x=1", "user#x", "user:x", "repos/a@b/c", "repos/a/b c", r"repos/a\b","repos/{owner}/x",
            "repos/a/b%2e%2e", "user\n", "repos/a/b\0", "http://x", "api.github.com/user", "/../user", "repos/./x",
        ] {
            assert!(ApiPath::new(bad, &[]).is_err(), "{bad:?}");
        }
        assert!(ApiPath::new(&format!("repos/{}", "a/".repeat(200)), &[]).is_err());
        assert!(ApiPath::new(&format!("users/{}", "a".repeat(65)), &[]).is_err());
    }

    #[test]
    fn query_is_encoded_and_keys_checked() {
        let path = ApiPath::new("user/repos", &[("per_page", "100"), ("affiliation", "owner,collaborator"), ("q", "a b&c=d")]).unwrap();
        assert_eq!(path.as_str(), "user/repos?per_page=100&affiliation=owner%2Ccollaborator&q=a%20b%26c%3Dd");
        for key in ["", "A", "a b", "a=b", "-x", "a&b"] {
            assert!(ApiPath::new("user", &[(key, "1")]).is_err(), "{key}");
        }
    }

    #[test]
    fn next_links_give_only_a_page_number_on_the_api_host() {
        assert_eq!(ApiPath::next_page("https://api.github.com/user/repos?per_page=100&page=2"), Some(2));
        assert_eq!(ApiPath::next_page("https://api.github.com/organizations/42/repos?page=17"), Some(17));
        for bad in [
            "https://evil.com/user/repos?page=2",
            "https://api.github.com.evil.com/user/repos?page=2",
            "http://api.github.com/user/repos?page=2",
            "https://api.github.com/user/repos",
            "https://api.github.com/user/repos?page=",
            "https://api.github.com/user/repos?page=2x",
            "https://api.github.com/user/repos?page=-1",
            "https://api.github.com/user/repos?page=99999999",
        ] {
            assert_eq!(ApiPath::next_page(bad), None, "{bad}");
        }
    }

    #[test]
    fn organizations_and_e_mail_addresses() {
        for ok in ["acme", "acme-tools", "A1", "x".repeat(39).as_str()] {
            assert!(Org::new(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-a", "a-", "a--b", "a.b", "a_b", "a b", "a/b", "a/memberships/x", "..", "a?x", "a#", "\u{e4}", "x".repeat(40).as_str()] {
            assert!(Org::new(bad).is_err(), "{bad:?}");
        }
        for ok in ["a@b.co", "dave.o'neil+x@mail.example.com", "x_y@sub-1.example.org", &format!("{}@example.com", "a".repeat(64))] {
            assert!(Email::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "a", "@b.co", "a@", "a@b", "a@@b.co", "a@b@c.co", "a b@c.co", "a@b .co", ".a@b.co", "a.@b.co", "a..b@c.co", "a@.co", "a@b..co", "a@-b.co", "a@b-.co", "a@b.c", "a@1.2.3.44",
            "a@b.co\n", "\"a\"@b.co", "a,b@c.co", "a;b@c.co", "<a@b.co>", "a@b.co,c@d.co", "\u{e4}@b.co", "a@\u{e4}.co", "a\\@b.co", &format!("{}@example.com", "a".repeat(65)),
            &format!("a@{}.co", "b".repeat(64)), &format!("a@{}co", "b.".repeat(150)),
        ] {
            assert!(Email::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn repos_and_etags() {
        for ok in ["acme/board", "a/b", "Acme-1/my.repo_x", "a/.github"] {
            assert!(Repo::new(ok).is_ok(), "{ok}");
        }
        for bad in ["", "a", "a/", "/b", "a/b/c", "-a/b", "a-/b", "a--b/c", "a/..", "a/b..c", "a b/c", "a/b c", "a/b?x", "a/b#1", r"a\b/c", "a/b\n", "\u{e4}/b", "../x/y"] {
            assert!(Repo::new(bad).is_err(), "{bad:?}");
        }
        assert!(Etag::new("W/\"i-acme-1\"").is_some());
        for bad in ["", "a b", "a\nb", "a\"; rm", &"x".repeat(200)] {
            assert!(Etag::new(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn branches_and_commits_of_a_pull_request() {
        for ok in ["ticket-1", "ticket-12-fix-the-login", "ticket-12-a", "ticket-7-2", "ticket-9-a--b"] {
            assert!(TicketBranch::new(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "main", "master", "ticket", "ticket-", "ticket-0", "ticket-x", "ticket-1-", "ticket-01", "Ticket-1", "ticket-1-A", "ticket-1-a_b", "ticket-1/x", "ticket-1-a b", "evil:ticket-1", "ticket-1:main",
            "refs/heads/ticket-1", "ticket-1-a\n", "ticket-1-\u{e4}", "ticket-1..2", "-ticket-1", &format!("ticket-1-{}", "a".repeat(120)), &format!("ticket-{}", "9".repeat(19)),
        ] {
            assert!(TicketBranch::new(bad).is_err(), "{bad:?}");
        }
        for ok in ["main", "master", "release/1.x", "feature/\u{e4}", "v2+rc"] {
            assert!(BaseBranch::new(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-x", "/x", "x/", "a..b", "a//b", "a b", "a:b", "a~1", "a^", "a?", "a*", "a[", "a\\b", "@", "a@{1}", "x.lock", ".x", "a/.x", "x.", "a\nb", &"x".repeat(201)] {
            assert!(BaseBranch::new(bad).is_err(), "{bad:?}");
        }
        assert!(Sha::new(&"0a".repeat(20)).is_ok() && Sha::new(&"f".repeat(64)).is_ok());
        for bad in ["", "abc1234", &"A".repeat(40), &"g".repeat(40), &"a".repeat(41), "HEAD", "main"] {
            assert!(Sha::new(bad).is_err(), "{bad:?}");
        }
    }
}
