use crate::shell::quote;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub const SCRIPT: &str = include_str!("fence.sh");
// Not under XDG_CACHE_HOME: the fence runs in the session's shell and the reader over ssh, where
// that variable can differ.
pub const FOLDER: &str = "$HOME/.cache/yardbell";
const MAX: usize = 600;
pub const REFUSED: &str =
    "Yardbell: agents do not merge. The person was asked to merge it, so stop here and say that it is ready.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeAsked {
    pub at: u64,
    pub what: String,
    pub repo: String,
    pub folder: String,
}

// Named after the script, so a session keeps the fence it started with when a newer Yardbell
// installs another one. The folder is only made whole, so a session never finds half of it.
pub fn install_script() -> String {
    let mut hasher = DefaultHasher::new();
    SCRIPT.hash(&mut hasher);
    format!(
        "umask 077; d=\"{FOLDER}/bin-{:016x}\"; \
         if [ -f \"$d/.yardbell-fence\" ]; then cat >/dev/null; else \
         t=\"$d.$$\"; rm -rf \"$t\"; \
         {{ mkdir -p \"$t\" && cat >\"$t/gh\" && chmod 700 \"$t/gh\" && cp \"$t/gh\" \"$t/glab\" && cp \"$t/gh\" \"$t/git\" \
         && cp \"$t/gh\" \"$t/merge-tool\" \
         && : >\"$t/.yardbell-fence\"; }} || {{ rm -rf \"$t\"; exit 1; }}; \
         if [ -d \"$d\" ]; then rm -rf \"$t\"; else mv \"$t\" \"$d\" || {{ rm -rf \"$t\"; exit 1; }}; fi; \
         fi; echo \"$d\"",
        hasher.finish()
    )
}

// Runs where a session is about to start, with its name in $n, so what an earlier session of that
// name asked to merge never comes back as the new one's.
pub fn clear_script() -> String {
    format!("rm -f \"{FOLDER}/merges/$n\"")
}

pub fn prefix(folder: &str, protect_main: bool) -> String {
    let folder = quote(folder);
    let protect = if protect_main {
        " YARDBELL_PROTECT_MAIN=1"
    } else {
        ""
    };
    format!("PATH={folder}:\"$PATH\" YARDBELL_FENCE={folder}{protect}")
}

pub fn parse(text: &str) -> Option<MergeAsked> {
    if text.len() > MAX || text.chars().any(|c| c.is_control() && c != '\n') {
        return None;
    }
    let lines: Vec<&str> = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect();
    let [at, what, repo, folder] = lines.as_slice() else {
        return None;
    };
    if !folder.starts_with('/') {
        return None;
    }
    Some(MergeAsked {
        at: at.parse().ok()?,
        what: what.to_string(),
        repo: repo.to_string(),
        folder: folder.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};
    use std::time::{Duration, Instant};

    const REFUSED: &str = "Yardbell: agents do not merge. The person was asked to merge it, so stop here and say that it is ready.\n";

    // A stand-in prints what reached it, one argument in each pair of brackets.
    const STAND_IN: &str = "#!/bin/sh\nprintf '%s:' \"${0##*/}\"; for a in \"$@\"; do printf '[%s]' \"$a\"; done; echo; [ -z \"$READ\" ] || cat; exit ${EXIT:-0}\n";

    struct Machine {
        home: tempfile::TempDir,
        fence: String,
        path: String,
    }

    fn executable(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn machine() -> Machine {
        let home = tempfile::tempdir().unwrap();
        let stand = home.path().join("stand");
        for name in ["gh", "glab"] {
            executable(&stand.join(name), STAND_IN);
        }
        executable(
            &stand.join("tmux"),
            "#!/bin/sh\n[ \"$*\" = \"display -p -t %7 #{session_name}\" ] && echo hp-app\n",
        );
        let path = format!("{}:/usr/bin:/bin", stand.display());
        let fence = install(home.path(), &path);
        Machine { home, fence, path }
    }

    fn install(home: &Path, path: &str) -> String {
        let out = shell(home, path, &install_script(), SCRIPT, home);
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn shell(home: &Path, path: &str, script: &str, input: &str, dir: &Path) -> Output {
        let mut child = Command::new("sh")
            .args(["-c", script])
            .current_dir(dir)
            .env_clear()
            .env("HOME", home)
            .env("PATH", path)
            .env("TMUX_PANE", "%7")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "A")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "A")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        let started = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if started.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                panic!("{script} still runs after 20 seconds");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        child.wait_with_output().unwrap()
    }

    impl Machine {
        fn run(&self, protect_main: bool, command: &str) -> Output {
            self.run_in(protect_main, command, "", self.home.path())
        }

        fn run_in(&self, protect_main: bool, command: &str, input: &str, dir: &Path) -> Output {
            let script = format!(
                "{} sh -c {}",
                prefix(&self.fence, protect_main),
                quote(command)
            );
            shell(self.home.path(), &self.path, &script, input, dir)
        }

        fn asked(&self) -> Option<String> {
            std::fs::read_to_string(self.home.path().join(".cache/yardbell/merges/hp-app")).ok()
        }

        fn forget(&self) {
            let _ = std::fs::remove_file(self.home.path().join(".cache/yardbell/merges/hp-app"));
        }
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).to_string()
    }

    #[test]
    fn a_merge_is_refused_and_written_down() {
        let m = machine();
        let dir = std::fs::canonicalize(m.home.path()).unwrap();
        let refused = [
            ("gh pr merge 12", "12", ""),
            ("gh pr merge --squash 12", "12", ""),
            ("gh pr merge -R octo/app 12", "12", "octo/app"),
            ("gh pr --repo octo/app merge feature-x", "feature-x", "octo/app"),
            ("gh pr merge -t 'a title' --auto", "", ""),
            ("gh pr merge https://github.com/octo/app/pull/12", "https://github.com/octo/app/pull/12", ""),
            ("gh api -X PUT repos/octo/app/pulls/12/merge", "12", "octo/app"),
            ("gh api --method=PUT /repos/octo/app/pulls/12/merge -f merge_method=squash", "12", "octo/app"),
            ("gh api repos/octo/app/merges -f base=main -f head=x", "", "octo/app"),
            ("gh api graphql -f query='mutation { mergePullRequest(input: {pullRequestId: \"x\"}) { clientMutationId } }'", "", ""),
            ("gh api graphql -f query='mutation { enablePullRequestAutoMerge(input: {}) { clientMutationId } }'", "", ""),
            ("gh api graphql -f query='mutation { enqueuePullRequest(input: {}) { clientMutationId } }'", "", ""),
            ("glab mr merge 5", "5", ""),
            ("glab mr accept 5 -R group/app", "5", "group/app"),
            ("glab mr merge -m 'merge it' 5", "5", ""),
            ("glab api -X PUT projects/1/merge_requests/5/merge", "5", ""),
            ("glab api graphql -f query='mutation { mergeRequestAccept(input: {}) { errors } }'", "", ""),
        ];
        for (command, what, repo) in refused {
            m.forget();
            let out = m.run(false, command);
            assert_eq!(out.status.code(), Some(1), "{command}: {out:?}");
            assert_eq!(text(&out.stderr), REFUSED, "{command}");
            assert_eq!(text(&out.stdout), "", "{command} reached the real one");
            let asked = parse(
                &m.asked()
                    .unwrap_or_else(|| panic!("{command} was not written down")),
            )
            .unwrap_or_else(|| panic!("{command} wrote what does not parse"));
            assert_eq!(
                (asked.what.as_str(), asked.repo.as_str()),
                (what, repo),
                "{command}"
            );
            assert_eq!(
                std::fs::canonicalize(&asked.folder).unwrap(),
                dir,
                "{command}"
            );
            assert!(asked.at > 1_700_000_000, "{command}");
        }
        let through = [
            "gh pr merge --help",
            "gh pr merge 12 --disable-auto",
            "glab mr merge -h",
            "gh api repos/octo/app/pulls/12/merge",
            "gh api -X GET repos/octo/app/pulls/12/merge",
        ];
        for command in through {
            m.forget();
            let out = m.run(false, command);
            assert!(out.status.success(), "{command}: {out:?}");
            assert!(
                text(&out.stdout).starts_with(&command[..command.find(' ').unwrap()]),
                "{command}: {out:?}"
            );
            assert_eq!(m.asked(), None, "{command}");
        }
    }

    #[test]
    fn a_refusal_outside_a_session_writes_nothing() {
        let m = machine();
        let script = format!(
            "unset TMUX_PANE; {} gh pr merge 12",
            prefix(&m.fence, false)
        );
        let out = shell(m.home.path(), &m.path, &script, "", m.home.path());
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(text(&out.stderr), REFUSED);
        assert_eq!(m.asked(), None);
    }

    fn repo(m: &Machine) -> PathBuf {
        let work = m.home.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let out = m.run_in(
            false,
            "git init -q -b main && git commit -q --allow-empty -m 'gh pr merge 12'",
            "",
            &work,
        );
        assert!(out.status.success(), "{out:?}");
        work
    }

    #[test]
    fn what_only_mentions_a_merge_goes_through() {
        let m = machine();
        let work = repo(&m);
        let out = m.run_in(true, "git log --oneline --grep 'gh pr merge'", "", &work);
        assert!(out.status.success(), "{out:?}");
        assert!(text(&out.stdout).contains("gh pr merge 12"), "{out:?}");
        for command in [
            "gh pr list --search merge",
            "gh search prs 'pr merge'",
            "gh pr comment 12 --body 'gh pr merge 12'",
            "gh pr create --title merge --body 'run gh pr merge'",
            "gh issue create --title 'pr merge'",
            "glab mr list --search merge",
            "glab mr note 5 -m 'glab mr merge 5'",
            "gh api repos/octo/app/pulls/12",
        ] {
            let out = m.run(false, command);
            assert!(out.status.success(), "{command}: {out:?}");
            assert_eq!(text(&out.stderr), "", "{command}");
        }
        assert_eq!(m.asked(), None);
    }

    #[test]
    fn everything_else_reaches_the_real_command() {
        let m = machine();
        let out = m.run(
            false,
            "gh issue create --title 'two  words' --body \"it's \\\"quoted\\\"\" ''",
        );
        assert_eq!(
            text(&out.stdout),
            "gh:[issue][create][--title][two  words][--body][it's \"quoted\"][]\n"
        );
        let out = m.run_in(false, "READ=1 glab api -", "from stdin\n", m.home.path());
        assert_eq!(text(&out.stdout), "glab:[api][-]\nfrom stdin\n");
        let out = m.run(false, "EXIT=7 gh pr view 12");
        assert_eq!(out.status.code(), Some(7));
        let work = repo(&m);
        let out = m.run_in(true, "git rev-parse --abbrev-ref HEAD", "", &work);
        assert_eq!(text(&out.stdout), "main\n", "{out:?}");
    }

    #[test]
    fn a_missing_command_says_so() {
        let m = machine();
        let stand = m.home.path().join("stand");
        let script = format!(
            "PATH={}:{} YARDBELL_FENCE=x; export PATH; glab mr list",
            quote(&m.fence),
            quote(&stand.join("none").display().to_string())
        );
        let out = shell(m.home.path(), &m.path, &script, "", m.home.path());
        assert_eq!(out.status.code(), Some(127), "{out:?}");
        assert_eq!(text(&out.stderr), "glab: command not found\n");
    }

    #[test]
    fn a_second_fence_or_a_wrapper_in_front_does_not_loop() {
        let m = machine();
        let other = m.home.path().join(".cache/yardbell/bin-older");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(".yardbell-fence"), "").unwrap();
        executable(&other.join("gh"), SCRIPT);
        let wrap = m.home.path().join("wrap");
        executable(
            &wrap.join("gh"),
            "#!/bin/sh\necho wrapped\nexec gh \"$@\"\n",
        );
        let script = format!(
            "PATH={}:{}:{}:{}; export PATH; gh pr view 12",
            quote(&m.fence),
            quote(&other.display().to_string()),
            quote(&wrap.display().to_string()),
            m.path
        );
        let out = shell(m.home.path(), &m.path, &script, "", m.home.path());
        assert!(out.status.success(), "{out:?}");
        assert_eq!(text(&out.stdout), "wrapped\ngh:[pr][view][12]\n");
    }

    struct Remote {
        work: PathBuf,
        bare: PathBuf,
    }

    fn remote(m: &Machine) -> Remote {
        let bare = m.home.path().join("remote.git");
        let work = m.home.path().join("clone");
        let setup = format!(
            "git init -q --bare -b main {bare} && git init -q -b main seed && cd seed \
             && git commit -q --allow-empty -m one && git push -q {bare} main && cd .. \
             && git clone -q {bare} {work} && cd {work} && git commit -q --allow-empty -m two \
             && git branch feature",
            bare = quote(&bare.display().to_string()),
            work = quote(&work.display().to_string()),
        );
        let out = shell(m.home.path(), &m.path, &setup, "", m.home.path());
        assert!(out.status.success(), "{out:?}");
        Remote { work, bare }
    }

    impl Remote {
        fn main(&self, m: &Machine) -> String {
            let out = shell(
                m.home.path(),
                &m.path,
                "git rev-parse --verify -q main || echo none",
                "",
                &self.bare,
            );
            text(&out.stdout)
        }
    }

    #[test]
    fn a_push_to_main_is_refused_only_where_it_is_protected() {
        let m = machine();
        let pushes = [
            "git push origin HEAD:main",
            "git push origin +feature:main",
            "git push origin :main",
            "git push --all origin",
            "git push",
            "git -c alias.up=push up origin HEAD:main",
            "git push -q origin HEAD:main",
            "git push --quiet origin HEAD:main",
            "git push origin HEAD:main --no-dry-run",
            "git push origin HEAD:main --no-porcelain",
            "git push origin -- HEAD:main",
        ];
        for push in pushes {
            let r = remote(&m);
            let before = r.main(&m);
            let out = m.run_in(true, push, "", &r.work);
            assert_eq!(out.status.code(), Some(1), "{push}: {out:?}");
            assert_eq!(
                text(&out.stderr),
                "Yardbell: agents do not push to main here. Push a branch and open a pull request.\n",
                "{push}"
            );
            assert_eq!(r.main(&m), before, "{push} changed main");
            assert_eq!(m.asked(), None, "{push} was written down as a merge");
            std::fs::remove_dir_all(&r.work).unwrap();
            std::fs::remove_dir_all(&r.bare).unwrap();
        }
        let r = remote(&m);
        for push in [
            "git push origin feature",
            "git push -q origin feature",
            "git push --dry-run origin HEAD:main",
            "git push origin main~1:main",
        ] {
            let out = m.run_in(true, push, "", &r.work);
            assert!(out.status.success(), "{push}: {out:?}");
        }
        let before = r.main(&m);
        let out = m.run_in(false, "git push -q origin HEAD:main", "", &r.work);
        assert!(out.status.success(), "{out:?}");
        assert_ne!(r.main(&m), before, "an unprotected folder pushes to main");
    }

    #[test]
    fn a_push_that_cannot_be_checked_is_not_made() {
        let m = machine();
        let r = remote(&m);
        let out = m.run_in(true, "git push /nowhere/at/all HEAD:feature", "", &r.work);
        assert_eq!(out.status.code(), Some(128), "{out:?}");
        let err = text(&out.stderr);
        assert_eq!(err.matches("/nowhere/at/all").count(), 1, "{err}");
    }

    #[test]
    fn a_request_that_is_too_long_or_broken_is_nothing() {
        assert_eq!(
            parse("1700000000\n12\nocto/app\n/home/a/app\n"),
            Some(MergeAsked {
                at: 1_700_000_000,
                what: "12".into(),
                repo: "octo/app".into(),
                folder: "/home/a/app".into(),
            })
        );
        assert!(parse("1700000000\n\n\n/home/a/app").is_some());
        assert_eq!(parse(&format!("1\n{}\n\n/a\n", "x".repeat(600))), None);
        assert_eq!(parse("1\n12\n/a\n"), None);
        assert_eq!(parse("1\n12\n\n/a\nmore\n"), None);
        assert_eq!(parse("soon\n12\n\n/a\n"), None);
        assert_eq!(parse("1\n12\n\nrelative\n"), None);
        assert_eq!(parse("1\n1\u{1b}[2J\n\n/a\n"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn a_new_session_of_that_name_starts_without_it() {
        let home = tempfile::tempdir().unwrap();
        let merges = home.path().join(".cache/yardbell/merges");
        std::fs::create_dir_all(&merges).unwrap();
        for name in ["hp-app", "hp-app-2"] {
            std::fs::write(merges.join(name), "1\n12\n\n/a\n").unwrap();
        }
        let script = format!("n=hp-app; {}", clear_script());
        let out = shell(home.path(), "/usr/bin:/bin", &script, "", home.path());
        assert!(out.status.success(), "{out:?}");
        assert!(!merges.join("hp-app").exists());
        assert!(merges.join("hp-app-2").exists());
    }

    #[test]
    fn a_second_install_keeps_the_folder() {
        let m = machine();
        assert_eq!(install(m.home.path(), &m.path), m.fence);
        for name in ["gh", "glab", "git"] {
            let file = Path::new(&m.fence).join(name);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), SCRIPT);
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{name}");
        }
    }
}
