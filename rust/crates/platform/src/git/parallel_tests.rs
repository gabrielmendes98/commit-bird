use super::super::proc::testing::Lab;
use super::{Cancel, ParallelTree};
use commit_bird_core::workbench::new_id;
use std::path::Path;

fn session(lab: &Lab, repo: &Path) -> ParallelTree {
    let git = lab.git();
    let c = Cancel::new();
    let tree = ParallelTree::new(repo, &lab.root.join("parallel"), &new_id()).unwrap();
    let (branch, tip) = ParallelTree::parent(&git, repo, &c).unwrap();
    tree.create(&git, &branch, &tip, &c).unwrap();
    tree.verify_launch(&git, &c).unwrap();
    tree
}

#[test]
fn siblings_merge_in_sequence_and_retire_only_their_own_refs() {
    let lab = Lab::new();
    let git = lab.git();
    let repo = lab.repository("project", "main");
    let c = Cancel::new();
    let one = session(&lab, &repo);
    let two = session(&lab, &repo);
    lab.commit(one.path(), "one", "first", "one");
    lab.commit(two.path(), "two", "second", "two");
    assert!(one.cleanup(&git, "main", &c).is_err());
    let stale = two.review(&git, "main", &c).unwrap();
    for tree in [&one, &two] {
        let review = tree.review(&git, "main", &c).unwrap();
        assert_eq!(review.commits, 1);
        assert_eq!(review.blocked, None);
        tree.merge(&git, "main", &review, &c).unwrap();
        assert_eq!(tree.cleanup(&git, "main", &c).unwrap(), None);
        assert!(git.local_branch(&repo, tree.branch(), &c).unwrap().is_none());
        if tree.path() == one.path() {
            assert!(two.merge(&git, "main", &stale, &c).is_err());
            assert!(!two.path().join("one").exists());
        }
    }
    assert!(repo.join("one").exists() && repo.join("two").exists());
    assert_eq!(git.worktrees(&repo, &c).unwrap().len(), 1);
}

#[test]
fn conflicts_are_tested_off_both_checkouts() {
    let lab = Lab::new();
    let git = lab.git();
    let repo = lab.repository("project", "main");
    let c = Cancel::new();
    let tree = session(&lab, &repo);
    lab.commit(tree.path(), "a.txt", "left\n", "left");
    lab.commit(&repo, "a.txt", "right\n", "right");
    let review = tree.review(&git, "main", &c).unwrap();
    assert_eq!(review.conflicts, ["a.txt"]);
    assert!(tree.merge(&git, "main", &review, &c).is_err());
    assert_eq!(git.worktrees(&repo, &c).unwrap().len(), 2);
    for p in [&*repo, tree.path()] {
        assert!(git.status(p, false, &c).unwrap().is_clean());
    }
}

#[test]
fn parent_ignored_files_are_never_overwritten_by_a_fast_forward() {
    let lab = Lab::new();
    let git = lab.git();
    let repo = lab.repository("project", "main");
    let c = Cancel::new();
    let tree = session(&lab, &repo);
    lab.commit(tree.path(), "local.txt", "from the session", "tracked");
    lab.commit(&repo, ".gitignore", "local.txt\n", "ignore local data");
    std::fs::write(repo.join("local.txt"), "private").unwrap();
    let review = tree.review(&git, "main", &c).unwrap();
    assert!(tree.merge(&git, "main", &review, &c).is_err());
    assert_eq!(std::fs::read_to_string(repo.join("local.txt")).unwrap(), "private");
    assert!(tree.path().is_dir());
}

#[test]
fn a_different_checkout_cannot_be_retired_and_parent_must_have_a_commit() {
    let lab = Lab::new();
    let git = lab.git();
    let repo = lab.root.join("new");
    let c = Cancel::new();
    std::fs::create_dir_all(&repo).unwrap();
    assert!(ParallelTree::parent(&git, &repo, &c).is_err());
    lab.run(&repo, &["init", "-q", "-b", "main"]);
    assert!(ParallelTree::parent(&git, &repo, &c).unwrap_err().contains("first commit"));
    lab.commit(&repo, "a", "contents", "initial");
    let tree = session(&lab, &repo);
    let different = lab.repository("other", "main");
    let other = ParallelTree::new(
        &different,
        tree.path().parent().unwrap(),
        tree.path().file_name().unwrap().to_str().unwrap(),
    )
    .unwrap();
    assert!(other.cleanup(&git, "main", &c).is_err());
    assert!(tree.path().is_dir());
    lab.run(&repo, &["worktree", "lock", tree.path().to_str().unwrap()]);
    assert!(tree.cleanup(&git, "main", &c).is_err());
    lab.run(&repo, &["worktree", "unlock", tree.path().to_str().unwrap()]);
    assert!(tree.cleanup(&git, "main", &c).is_ok());
}

#[test]
fn dirty_moved_or_switched_work_is_protected() {
    let lab = Lab::new();
    let git = lab.git();
    let repo = lab.repository("project", "main");
    let c = Cancel::new();
    assert!(ParallelTree::new(&repo, &lab.root, "../project").is_err());
    let tree = session(&lab, &repo);
    let dir = tree.path();
    std::fs::write(dir.join("mine"), "do not lose").unwrap();
    assert!(tree.cleanup(&git, "main", &c).is_err());
    lab.commit(dir, "mine", "v1", "first");
    let stale = tree.review(&git, "main", &c).unwrap();
    lab.commit(dir, ".gitignore", "hidden\n", "ignore");
    assert!(tree.merge(&git, "main", &stale, &c).is_err());
    let review = tree.review(&git, "main", &c).unwrap();
    std::fs::write(repo.join("mine"), "local").unwrap();
    assert!(tree.merge(&git, "main", &review, &c).is_err());
    std::fs::remove_file(repo.join("mine")).unwrap();
    lab.run(&repo, &["checkout", "-b", "other"]);
    assert!(tree.merge(&git, "main", &review, &c).is_err());
    lab.run(&repo, &["checkout", "main"]);
    tree.merge(&git, "main", &review, &c).unwrap();
    std::fs::write(dir.join("hidden"), "private").unwrap();
    assert!(tree.cleanup(&git, "main", &c).unwrap_err().contains("ignored"));
    assert!(dir.join("hidden").exists());
    lab.run(dir, &["checkout", "-b", "manual"]);
    assert!(tree.verify_launch(&git, &c).is_err());
    assert!(tree.review(&git, "main", &c).is_err());
}
