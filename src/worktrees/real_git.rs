use super::cleanup::RemoveError;
use super::integrate::{Integration, Method};
use super::testing::local;
use super::Worktrees;
use crate::folders::Folders;
use crate::shell::RealRunner;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn commit(dir: &Path, file: &str, text: &str, message: &str) {
    write(&dir.join(file), text);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

struct Rig {
    _dir: tempfile::TempDir,
    // git reports real paths, and on macOS the temp dir sits under the /var symlink.
    root: std::path::PathBuf,
    worktrees: Worktrees,
    folders: Folders,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let runner = Arc::new(RealRunner::default());
    let ssh = crate::ssh::Ssh::new(dir.path().join("state"));
    Rig {
        worktrees: Worktrees::new(runner.clone(), ssh.clone()),
        folders: Folders::new(runner, ssh),
        root: dir.path().canonicalize().unwrap(),
        _dir: dir,
    }
}

fn repo(at: &Path) -> String {
    git(
        at.parent().unwrap(),
        &["init", "-q", "-b", "main", at.to_str().unwrap()],
    );
    commit(at, "app.txt", "one\ntwo\nthree\n", "init");
    at.to_str().unwrap().to_string()
}

#[tokio::test]
async fn integrate_merges_in_order_and_stops_at_a_conflict() {
    let r = rig();
    let app = r.root.as_path().join("app");
    let path = repo(&app);
    for (branch, file, text) in [
        ("eng-1-api", "api.txt", "api\n"),
        ("eng-1-web", "web.txt", "web\n"),
        ("eng-1-clash", "app.txt", "one\nCLASH\nthree\n"),
        ("eng-1-late", "late.txt", "late\n"),
    ] {
        git(&app, &["checkout", "-q", "-b", branch, "main"]);
        commit(&app, file, text, branch);
    }
    git(&app, &["checkout", "-q", "main"]);
    commit(&app, "app.txt", "one\nMAIN\nthree\n", "main moves on");
    let m = local("here", r.root.as_path().to_str().unwrap());
    for method in [Method::Merge, Method::Rebase] {
        let into = format!("together-{method:?}").to_lowercase();
        let plan = Integration {
            base: "main".into(),
            branches: ["eng-1-api", "eng-1-web", "eng-1-clash", "eng-1-late"]
                .map(String::from)
                .to_vec(),
            into: into.clone(),
            method,
        };
        let done = r
            .worktrees
            .integrate(&r.folders, &m, &path, &plan)
            .await
            .unwrap();
        assert_eq!(done.merged, ["eng-1-api", "eng-1-web"], "{method:?}");
        let conflict = done.conflict.clone().unwrap();
        assert_eq!(conflict.branch, "eng-1-clash");
        assert_eq!(conflict.files, ["app.txt"]);
        assert_eq!(done.pending, ["eng-1-late"]);
        let wt = Path::new(&done.path);
        assert!(wt.join("api.txt").exists() && wt.join("web.txt").exists());
        assert_eq!(
            git(wt, &["status", "--porcelain"]),
            "",
            "the conflict was undone"
        );
        assert_eq!(git(wt, &["branch", "--show-current"]), into);
        assert_eq!(git(&app, &["branch", "--show-current"]), "main");
        assert_eq!(
            std::fs::read_to_string(app.join("app.txt")).unwrap(),
            "one\nMAIN\nthree\n"
        );
    }
}

#[tokio::test]
async fn handoff_moves_commits_and_uncommitted_changes_without_pushing() {
    let r = rig();
    let origin = r.root.as_path().join("origin.git");
    git(
        r.root.as_path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            origin.to_str().unwrap(),
        ],
    );
    let seed = r.root.as_path().join("seed");
    repo(&seed);
    git(
        &seed,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&seed, &["push", "-q", "origin", "main"]);
    let from = r.root.as_path().join("hp");
    let to = r.root.as_path().join("mini");
    std::fs::create_dir_all(&from).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    git(&from, &["clone", "-q", origin.to_str().unwrap(), "app"]);
    git(&to, &["clone", "-q", origin.to_str().unwrap(), "app"]);
    let src = from.join("app");
    git(&src, &["checkout", "-q", "-b", "eng-7-move"]);
    commit(&src, "feature.txt", "committed\n", "feature");
    std::fs::write(src.join("app.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    write(&src.join("new/notes.md"), "not committed yet\n");
    std::fs::write(src.join("logo.bin"), [0u8, 159, 146, 150, 255, 0, 1]).unwrap();
    git(&src, &["add", "app.txt"]);
    let index_before = std::fs::read(src.join(".git/index")).unwrap();

    let hp = local("hp", from.to_str().unwrap());
    let mini = local("mini", to.to_str().unwrap());
    let target_repo = to.join("app");
    let (moved, landed) = r
        .worktrees
        .hand_over(
            &hp,
            src.to_str().unwrap(),
            &mini,
            target_repo.to_str().unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(moved.branch, "eng-7-move");
    assert!(landed.created && landed.applied, "{landed:?}");
    let wt = Path::new(&landed.path);
    assert_eq!(
        landed.path,
        crate::folders::worktree_dir(target_repo.to_str().unwrap(), "eng-7-move")
    );
    assert_eq!(git(wt, &["rev-parse", "HEAD"]), moved.head);
    assert_eq!(
        std::fs::read_to_string(wt.join("feature.txt")).unwrap(),
        "committed\n"
    );
    assert_eq!(
        std::fs::read_to_string(wt.join("app.txt")).unwrap(),
        "one\ntwo\nthree\nfour\n"
    );
    assert_eq!(
        std::fs::read_to_string(wt.join("new/notes.md")).unwrap(),
        "not committed yet\n"
    );
    assert_eq!(
        std::fs::read(wt.join("logo.bin")).unwrap(),
        [0u8, 159, 146, 150, 255, 0, 1]
    );
    assert_eq!(git(&target_repo, &["branch", "--show-current"]), "main");
    assert_eq!(git(&target_repo, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&origin, &["branch", "--list", "eng-7-move"]),
        "",
        "nothing reached the remote"
    );
    assert_eq!(std::fs::read(src.join(".git/index")).unwrap(), index_before);
    assert_eq!(git(&src, &["log", "-1", "--format=%s"]), "feature");

    let again = r
        .worktrees
        .hand_over(
            &hp,
            src.to_str().unwrap(),
            &mini,
            target_repo.to_str().unwrap(),
        )
        .await
        .unwrap_err();
    assert!(again.contains("already has changes of its own"), "{again}");
}

#[tokio::test]
async fn cleanup_counts_only_work_that_would_be_lost() {
    let r = rig();
    let app = r.root.as_path().join("app");
    let path = repo(&app);
    let m = local("here", r.root.as_path().to_str().unwrap());
    let pick = crate::folders::Pick {
        branch: "eng-9".into(),
        new_branch: true,
        base: "main".into(),
    };
    let wt = r.folders.prepare(&m, &path, &pick, "main").await.unwrap();
    assert!(wt.created);
    let ins = r.worktrees.inspect(&m, &wt.path).await.unwrap();
    assert!(ins.linked && !ins.at_risk(), "{ins:?}");
    assert_eq!(ins.main, path);
    assert_eq!(ins.merged_into, "main");

    commit(Path::new(&wt.path), "x.txt", "x\n", "work");
    write(&Path::new(&wt.path).join("y.txt"), "y\n");
    let ins = r.worktrees.inspect(&m, &wt.path).await.unwrap();
    assert_eq!(ins.dirty, ["?? y.txt"]);
    assert_eq!(ins.unpushed.len(), 1, "{ins:?}");
    assert_eq!(ins.merged_into, "");
    let refused = r.worktrees.remove(&m, &ins, false, true).await.unwrap_err();
    assert!(matches!(refused, RemoveError::AtRisk(_)));
    assert!(Path::new(&wt.path).exists());

    let main = r.worktrees.inspect(&m, &path).await.unwrap();
    let err = r.worktrees.remove(&m, &main, true, true).await.unwrap_err();
    assert!(matches!(err, RemoveError::MainCheckout(_)));

    let done = r.worktrees.remove(&m, &ins, true, true).await.unwrap();
    assert!(!done.branch_deleted, "an unmerged branch stays");
    assert!(!Path::new(&wt.path).exists());
    assert!(app.join("app.txt").exists());
    assert_eq!(git(&app, &["branch", "--list", "eng-9"]), "eng-9");
}

#[tokio::test]
async fn a_folder_whose_changes_git_cannot_list_is_never_clean() {
    let r = rig();
    let app = r.root.as_path().join("app");
    let path = repo(&app);
    let m = local("here", r.root.as_path().to_str().unwrap());
    let pick = crate::folders::Pick {
        branch: "eng-10".into(),
        new_branch: true,
        base: "main".into(),
    };
    let wt = r.folders.prepare(&m, &path, &pick, "main").await.unwrap();
    write(&Path::new(&wt.path).join("y.txt"), "y\n");
    let index = git(Path::new(&wt.path), &["rev-parse", "--git-path", "index"]);
    std::fs::write(Path::new(&wt.path).join(index), "not an index").unwrap();
    let err = r.worktrees.inspect(&m, &wt.path).await.unwrap_err();
    assert!(err.contains("git status failed"), "{err}");
    let err = r.worktrees.inspect(&m, &path).await;
    assert!(err.is_ok(), "the main checkout still reads: {err:?}");
}

#[tokio::test]
async fn a_worktree_made_again_at_the_same_path_carries_no_mark_of_the_first() {
    let r = rig();
    let app = r.root.as_path().join("app");
    let path = repo(&app);
    let m = local("here", r.root.as_path().to_str().unwrap());
    let new = crate::folders::Pick {
        branch: "eng-11".into(),
        new_branch: true,
        base: "main".into(),
    };
    let first = r.folders.prepare(&m, &path, &new, "main").await.unwrap();
    let mark = first
        .made
        .clone()
        .expect("a worktree Yardbell makes is marked");
    let ins = r.worktrees.inspect(&m, &first.path).await.unwrap();
    assert_eq!(ins.made.as_deref(), Some(mark.as_str()));

    git(&app, &["worktree", "remove", &first.path]);
    git(&app, &["worktree", "add", "-q", &first.path, "eng-11"]);
    let ins = r.worktrees.inspect(&m, &first.path).await.unwrap();
    assert_eq!(ins.path, first.path);
    assert_eq!(ins.made, None);

    git(&app, &["worktree", "remove", &first.path]);
    let existing = crate::folders::Pick {
        new_branch: false,
        ..new
    };
    let again = r
        .folders
        .prepare(&m, &path, &existing, "main")
        .await
        .unwrap();
    assert_eq!(again.path, first.path);
    let ins = r.worktrees.inspect(&m, &again.path).await.unwrap();
    assert!(ins.made.is_some() && ins.made != Some(mark));
}

#[tokio::test]
async fn a_branch_with_no_commits_yet_has_none_to_lose_but_its_files_still_count() {
    let r = rig();
    let fresh = r.root.as_path().join("fresh");
    git(
        &r.root,
        &["init", "-q", "-b", "main", fresh.to_str().unwrap()],
    );
    let m = local("here", r.root.as_path().to_str().unwrap());
    let at = fresh.to_str().unwrap();
    let ins = r.worktrees.inspect(&m, at).await.unwrap();
    assert!(ins.unpushed.is_empty() && !ins.at_risk(), "{ins:?}");

    write(&fresh.join("notes.txt"), "n\n");
    let ins = r.worktrees.inspect(&m, at).await.unwrap();
    assert_eq!(ins.dirty, vec!["?? notes.txt".to_string()]);
    assert!(ins.at_risk());

    commit(&fresh, "a.txt", "a\n", "one");
    let first = git(&fresh, &["rev-parse", "HEAD"]);
    commit(&fresh, "b.txt", "b\n", "two");
    std::fs::remove_file(
        fresh
            .join(".git/objects")
            .join(&first[..2])
            .join(&first[2..]),
    )
    .unwrap();
    let err = r.worktrees.inspect(&m, at).await.unwrap_err();
    assert!(err.contains("git log failed"), "{err}");
}

#[tokio::test]
async fn a_linked_worktree_with_no_commits_yet_is_kept_while_it_has_files_and_removed_once_clean() {
    let r = rig();
    let app = r.root.as_path().join("app");
    let path = repo(&app);
    let m = local("here", r.root.as_path().to_str().unwrap());
    let at = r.root.as_path().join("app-worktrees").join("eng-12");
    let wt = at.to_str().unwrap();
    git(&app, &["worktree", "add", "-q", "--detach", wt]);
    git(&at, &["switch", "-q", "--orphan", "eng-12"]);

    write(&at.join("notes.txt"), "n\n");
    let ins = r.worktrees.inspect(&m, wt).await.unwrap();
    assert!(ins.linked, "{ins:?}");
    assert_eq!(ins.main, path);
    assert_eq!(ins.branch, "eng-12");
    assert_eq!(ins.dirty, ["?? notes.txt"]);
    let refused = r.worktrees.remove(&m, &ins, false, true).await.unwrap_err();
    assert!(matches!(refused, RemoveError::AtRisk(_)), "{refused:?}");
    assert!(at.join("notes.txt").exists());

    std::fs::remove_file(at.join("notes.txt")).unwrap();
    let ins = r.worktrees.inspect(&m, wt).await.unwrap();
    assert!(!ins.at_risk(), "{ins:?}");
    r.worktrees.remove(&m, &ins, false, true).await.unwrap();
    assert!(!at.exists());
    assert!(app.join("app.txt").exists());
}

#[tokio::test]
async fn inspect_names_the_real_worktree_however_its_path_is_written() {
    let r = rig();
    let app = r.root.as_path().join("app");
    repo(&app);
    let root = r.root.to_str().unwrap();
    let m = local("here", root);
    let real = format!("{root}/app-worktrees/eng-12");
    git(&app, &["worktree", "add", "-q", "-b", "eng-12", &real]);
    std::fs::create_dir_all(format!("{real}/src")).unwrap();
    std::os::unix::fs::symlink(&real, r.root.join("link")).unwrap();
    for written in [
        format!("{root}/./app-worktrees/eng-12"),
        format!("{root}/app/../app-worktrees/eng-12"),
        format!("{real}/"),
        format!("{real}/src"),
        format!("{root}/link"),
    ] {
        let ins = r.worktrees.inspect(&m, &written).await.unwrap();
        assert_eq!(ins.path, real, "{written}");
    }
    let gone = r.worktrees.inspect(&m, &format!("{root}/gone")).await;
    assert!(gone.is_err(), "{gone:?}");
}
