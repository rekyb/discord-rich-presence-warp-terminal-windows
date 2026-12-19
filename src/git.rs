//! Reads the current git branch straight from `.git/HEAD`, without spawning git.

use std::fs;
use std::path::Path;

/// Returns the branch name, a 7-char short hash when detached, or "" outside a repo.
pub fn git_branch(cwd: &Path) -> String {
    if cwd.as_os_str().is_empty() {
        return String::new();
    }
    cwd.ancestors().find_map(read_head).unwrap_or_default()
}

/// Reads `HEAD` of the repo rooted at `dir`; handles worktrees and submodules.
fn read_head(dir: &Path) -> Option<String> {
    let dot_git = dir.join(".git");
    let head = if dot_git.is_dir() {
        dot_git.join("HEAD")
    } else if dot_git.is_file() {
        let text = fs::read_to_string(&dot_git).ok()?;
        let gitdir = text.trim().trim_start_matches("gitdir:").trim();
        // `join` keeps an absolute gitdir as-is and resolves a relative one against `dir`.
        dir.join(gitdir).join("HEAD")
    } else {
        return None;
    };
    let head = fs::read_to_string(head).ok()?;
    let head = head.trim();
    Some(if head.starts_with("ref:") {
        head.strip_prefix("ref: refs/heads/")
            .unwrap_or(head)
            .to_owned()
    } else {
        head.chars().take(7).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn git_branch_reads_ref() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/feat/x\n").unwrap();
        assert_eq!(git_branch(dir.path()), "feat/x");
    }

    #[test]
    fn git_branch_detached_is_7_chars() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(
            dir.path().join(".git/HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(git_branch(dir.path()), "0123456");
    }

    #[test]
    fn git_branch_follows_gitdir_file() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("main/.git/worktrees/wt");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("HEAD"), "ref: refs/heads/wt-branch\n").unwrap();
        let wt = dir.path().join("wt");
        fs::create_dir(&wt).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", real.display())).unwrap();
        assert_eq!(git_branch(&wt), "wt-branch");
    }

    #[test]
    fn git_branch_follows_relative_gitdir_file() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("main/.git/worktrees/wt");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("HEAD"), "ref: refs/heads/rel-branch\n").unwrap();
        let wt = dir.path().join("wt");
        fs::create_dir(&wt).unwrap();
        fs::write(wt.join(".git"), "gitdir: ../main/.git/worktrees/wt\n").unwrap();
        assert_eq!(git_branch(&wt), "rel-branch");
    }

    #[test]
    fn git_branch_walks_up_to_parent() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let sub = dir.path().join("a/b");
        fs::create_dir_all(&sub).unwrap();
        assert_eq!(git_branch(&sub), "main");
    }

    #[test]
    fn git_branch_empty_outside_repo() {
        assert_eq!(git_branch(Path::new("")), "");
    }
}
