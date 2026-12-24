//! The reads a pull request needs, each a path built from checked values. They go through the
//! one `GET` there is (`Gh::get_if`); nothing here can write.
//!
//! The answers are read by `commit_bird_core::workbench::pulls`. The shapes are those of
//! docs.github.com/en/rest/pulls/pulls, /pulls/reviews, /checks/runs and /commits/statuses.

use super::error::GhError;
use super::proc::Cancel;
use super::validate::{BaseBranch, Repo, Sha};
use super::{Gh, Response};

/// One read of a pull request or of the commit it ends at. `repo` is `owner/name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRead<'a> {
    /// `pulls?head={owner}:{branch}&state=all`: the pull requests of a branch. GitHub ignores a
    /// filter it does not understand, so the answer is checked again by `pulls_of_branch`.
    OfBranch { repo: &'a str, branch: &'a str },
    /// `pulls/{number}`
    One { repo: &'a str, number: u64 },
    /// `pulls/{number}/files`: `truncated` in the answer means that there are more.
    Files { repo: &'a str, number: u64 },
    /// `pulls/{number}/reviews`
    Reviews { repo: &'a str, number: u64 },
    /// `commits/{sha}/check-runs`. An object, so only its first 100 are read; `parse_checks`
    /// compares them with `total_count`.
    CheckRuns { repo: &'a str, sha: &'a str },
    /// `commits/{sha}/status`, as above.
    Status { repo: &'a str, sha: &'a str },
}

type Query = Vec<(&'static str, String)>;

impl PullRead<'_> {
    /// The path and the query, or an error when a value is not valid.
    fn parts(&self) -> Result<(String, Query), GhError> {
        let path = |repo: &str, rest: String| Repo::new(repo).map(|repo| format!("repos/{}/{rest}", repo.as_str()));
        let number = |n: u64| if n > 0 { Ok(n) } else { Err(GhError::NoAccess) };
        let hundred = || vec![("per_page", "100".to_string())];
        Ok(match *self {
            Self::OfBranch { repo, branch } => {
                let owner = Repo::new(repo)?.owner().to_string();
                let head = format!("{owner}:{}", BaseBranch::new(branch)?.as_str());
                (path(repo, "pulls".into())?, vec![("head", head), ("state", "all".into()), ("per_page", "100".into())])
            }
            Self::One { repo, number: n } => (path(repo, format!("pulls/{}", number(n)?))?, Vec::new()),
            Self::Files { repo, number: n } => (path(repo, format!("pulls/{}/files", number(n)?))?, hundred()),
            Self::Reviews { repo, number: n } => (path(repo, format!("pulls/{}/reviews", number(n)?))?, hundred()),
            Self::CheckRuns { repo, sha } => (path(repo, format!("commits/{}/check-runs", Sha::new(sha)?.as_str()))?, hundred()),
            Self::Status { repo, sha } => (path(repo, format!("commits/{}/status", Sha::new(sha)?.as_str()))?, hundred()),
        })
    }
}

impl Gh {
    /// One read of a pull request as `account`. With `etag` an unchanged answer has status 304
    /// and no JSON (see [`Gh::get_if`]).
    pub fn read_pull(&self, account: &str, read: &PullRead, etag: Option<&str>, cancel: &Cancel) -> Result<Response, GhError> {
        let (path, query) = read.parts()?;
        let query: Vec<(&str, &str)> = query.iter().map(|(key, value)| (*key, value.as_str())).collect();
        self.get_if(account, &path, &query, etag, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::super::ApiPath;
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn the_six_paths() {
        let path = |read: PullRead| {
            let (path, query) = read.parts().unwrap();
            let query: Vec<(&str, &str)> = query.iter().map(|(k, v)| (*k, v.as_str())).collect();
            ApiPath::new(&path, &query).unwrap().as_str().to_string()
        };
        let repo = "acme/api";
        assert_eq!(path(PullRead::OfBranch { repo, branch: "ticket-12-login" }), "repos/acme/api/pulls?head=acme%3Aticket-12-login&state=all&per_page=100");
        assert_eq!(path(PullRead::One { repo, number: 7 }), "repos/acme/api/pulls/7");
        assert_eq!(path(PullRead::Files { repo, number: 7 }), "repos/acme/api/pulls/7/files?per_page=100");
        assert_eq!(path(PullRead::Reviews { repo, number: 7 }), "repos/acme/api/pulls/7/reviews?per_page=100");
        assert_eq!(path(PullRead::CheckRuns { repo, sha: SHA }), format!("repos/acme/api/commits/{SHA}/check-runs?per_page=100"));
        assert_eq!(path(PullRead::Status { repo, sha: SHA }), format!("repos/acme/api/commits/{SHA}/status?per_page=100"));
    }

    #[test]
    fn nothing_that_is_not_valid_makes_a_path() {
        let bad = [
            PullRead::OfBranch { repo: "acme", branch: "ticket-1" },
            PullRead::OfBranch { repo: "acme/api", branch: "" },
            PullRead::OfBranch { repo: "acme/api", branch: "evil:main" },
            PullRead::One { repo: "acme/api", number: 0 },
            PullRead::One { repo: "acme/../x", number: 1 },
            PullRead::Files { repo: "acme/api/pulls", number: 1 },
            PullRead::Reviews { repo: "", number: 1 },
            PullRead::CheckRuns { repo: "acme/api", sha: "main" },
            PullRead::CheckRuns { repo: "acme/api", sha: "../../user" },
            PullRead::Status { repo: "acme/api", sha: "abc1234" },
        ];
        for read in bad {
            assert_eq!(read.parts().unwrap_err(), GhError::NoAccess, "{read:?}");
        }
    }
}
