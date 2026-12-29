use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

// Every process an agent starts inherits this, also in a process group of its own.
pub(super) const MARK: &str = "YARDBELL_DISPATCH_TURN";
pub(super) const LOOK_EVERY: Duration = Duration::from_millis(500);
const ROUNDS: usize = 40;
const BETWEEN_ROUNDS: Duration = Duration::from_millis(5);

// The number of a process is given to another one later, so its start time is part of who it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Process {
    pid: u32,
    began: u64,
}

struct Seen {
    process: Process,
    parent: u32,
    group: u32,
    dead: bool,
    line: Option<Line>,
}

// Where a process comes from in numbers that macOS never gives out twice. They stay the same when
// its parent ends and when it turns into another program.
#[derive(Clone, Copy)]
struct Line {
    own: u64,
    parent: u64,
}

// What one agent started, found by its parent, its process group or the mark it inherited.
pub(super) struct Started {
    mark: String,
    leader: Option<Process>,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    processes: HashSet<Process>,
    // Kept when a process has gone, since what it started still names it.
    lines: HashSet<u64>,
}

impl Known {
    fn add(&mut self, s: &Seen) {
        self.processes.insert(s.process);
        self.lines.extend(s.line.map(|l| l.own));
    }
}

impl Started {
    pub(super) fn new(pid: Option<u32>, mark: &str) -> Started {
        let leader = pid.and_then(system::seen);
        let mut known = Known::default();
        if let Some(leader) = &leader {
            known.add(leader);
        }
        Started {
            mark: format!("{MARK}={mark}"),
            leader: leader.map(|s| s.process),
            known: Mutex::new(known),
        }
    }

    // True once the agent itself has ended, also before it was waited for.
    pub(super) fn agent_ended(&self) -> bool {
        self.leader.is_none_or(|leader| {
            !system::seen(leader.pid).is_some_and(|s| s.process == leader && !s.dead)
        })
    }

    // Looked at while the agent works too, since a process whose parent has gone cannot be traced
    // back by its parent any more.
    pub(super) fn look(&self) {
        self.look_at(&mut self.known.lock().expect("started lock"));
    }

    fn look_at(&self, known: &mut Known) -> Vec<Process> {
        let Some(leader) = self.leader else {
            return Vec::new();
        };
        let all: HashMap<u32, Seen> = system::all()
            .into_iter()
            .map(|s| (s.process.pid, s))
            .collect();
        known
            .processes
            .retain(|p| all.get(&p.pid).is_some_and(|s| s.process == *p));
        // The group's number is its own only for as long as the agent holds it.
        let group_held = known.processes.contains(&leader);
        for s in all.values() {
            let p = s.process;
            if known.processes.contains(&p) || p.began < leader.began {
                continue;
            }
            if (group_held && s.group == leader.pid) || system::carries(p, &self.mark) {
                known.add(s);
            }
        }
        loop {
            let children: Vec<&Seen> = all
                .values()
                .filter(|s| !known.processes.contains(&s.process))
                .filter(|s| s.process.began >= leader.began)
                .filter(|s| {
                    let parent = all.get(&s.parent);
                    parent.is_some_and(|parent| known.processes.contains(&parent.process))
                        || s.line.is_some_and(|l| known.lines.contains(&l.parent))
                })
                .collect();
            if children.is_empty() {
                break;
            }
            children.into_iter().for_each(|s| known.add(s));
        }
        known
            .processes
            .iter()
            .filter(|p| !all[&p.pid].dead)
            .copied()
            .collect()
    }

    // All of them are held still first, so that none can start another while the rest are ended.
    pub(super) fn end(&self) {
        let mut known = self.known.lock().expect("started lock");
        let mut held = HashSet::new();
        for _ in 0..ROUNDS {
            let new: Vec<Process> = self
                .look_at(&mut known)
                .into_iter()
                .filter(|p| !held.contains(p))
                .collect();
            if new.is_empty() {
                break;
            }
            for p in new {
                system::signal(p, libc::SIGSTOP);
                held.insert(p);
            }
        }
        for _ in 0..ROUNDS {
            let left = self.look_at(&mut known);
            if left.is_empty() {
                return;
            }
            for p in left {
                system::signal(p, libc::SIGKILL);
            }
            std::thread::sleep(BETWEEN_ROUNDS);
        }
    }
}

fn holds(block: &[u8], entry: &str) -> bool {
    block.split(|b| *b == 0).any(|e| e == entry.as_bytes())
}

#[cfg(not(target_os = "macos"))]
mod system {
    use super::{Process, Seen};

    pub(super) fn all() -> Vec<Seen> {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .filter_map(seen)
            .collect()
    }

    pub(super) fn seen(pid: u32) -> Option<Seen> {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        // The name stands in brackets and can hold anything, brackets and spaces too.
        let after = stat.iter().rposition(|b| *b == b')')? + 1;
        let rest = String::from_utf8_lossy(&stat[after..]).into_owned();
        let fields: Vec<&str> = rest.split_whitespace().collect();
        Some(Seen {
            process: Process {
                pid,
                began: fields.get(19)?.parse().ok()?,
            },
            parent: fields.get(1)?.parse().ok()?,
            group: fields.get(2)?.parse().ok()?,
            dead: matches!(fields[0], "Z" | "X"),
            line: None,
        })
    }

    pub(super) fn carries(p: Process, entry: &str) -> bool {
        std::fs::read(format!("/proc/{}/environ", p.pid)).is_ok_and(|e| super::holds(&e, entry))
            && seen(p.pid).is_some_and(|s| s.process == p)
    }

    // The descriptor stays with the process it was opened for, so nothing that got its number
    // since can be hit.
    pub(super) fn signal(p: Process, signal: i32) {
        let same = || seen(p.pid).is_some_and(|s| s.process == p);
        unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, p.pid as libc::pid_t, 0) as i32;
            if fd >= 0 {
                if same() {
                    let none = std::ptr::null::<libc::siginfo_t>();
                    libc::syscall(libc::SYS_pidfd_send_signal, fd, signal, none, 0);
                }
                libc::close(fd);
            } else if *libc::__errno_location() == libc::ENOSYS && same() {
                libc::kill(p.pid as libc::pid_t, signal);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{Line, Process, Seen};

    pub(super) fn all() -> Vec<Seen> {
        let mut pids = vec![0 as libc::pid_t; 16 * 1024];
        let bytes = std::mem::size_of_val(&pids[..]) as libc::c_int;
        let found = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        pids.truncate(found.max(0) as usize);
        pids.into_iter()
            .filter(|pid| *pid > 0)
            .filter_map(|pid| seen(pid as u32))
            .collect()
    }

    // struct proc_uniqidentifierinfo in Apple's sys/proc_info.h, which libc leaves out.
    const PROC_PIDUNIQIDENTIFIERINFO: libc::c_int = 17;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Unique {
        uuid: [u8; 16],
        own: u64,
        parent: u64,
        versions: [i32; 2],
        reserved: [u64; 2],
    }

    // Without this one, macOS says nothing about a process that has ended and was not waited for.
    const ENDED_TOO: u64 = 1;

    fn about<T: Copy>(pid: u32, flavor: libc::c_int) -> Option<T> {
        let size = std::mem::size_of::<T>() as libc::c_int;
        let mut info = std::mem::MaybeUninit::<T>::zeroed();
        unsafe {
            let to = info.as_mut_ptr().cast();
            let got = libc::proc_pidinfo(pid as libc::c_int, flavor, ENDED_TOO, to, size);
            (got == size).then(|| info.assume_init())
        }
    }

    pub(super) fn seen(pid: u32) -> Option<Seen> {
        let info: libc::proc_bsdinfo = about(pid, libc::PROC_PIDTBSDINFO)?;
        let line = about::<Unique>(pid, PROC_PIDUNIQIDENTIFIERINFO).map(|u| Line {
            own: u.own,
            parent: u.parent,
        });
        Some(Seen {
            process: Process {
                pid,
                began: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
            },
            parent: info.pbi_ppid,
            group: info.pbi_pgid,
            dead: info.pbi_status == libc::SZOMB,
            line,
        })
    }

    // macOS keeps this from us for its own programs, like /bin/sleep.
    pub(super) fn carries(p: Process, entry: &str) -> bool {
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, p.pid as libc::c_int];
        let mut size: libc::size_t = 0;
        let mut read = |to: *mut libc::c_void, size: &mut libc::size_t| unsafe {
            libc::sysctl(name.as_mut_ptr(), 3, to, size, std::ptr::null_mut(), 0) == 0
        };
        if !read(std::ptr::null_mut(), &mut size) {
            return false;
        }
        let mut block = vec![0u8; size];
        if !read(block.as_mut_ptr().cast(), &mut size) {
            return false;
        }
        block.truncate(size);
        super::holds(&block, entry) && seen(p.pid).is_some_and(|s| s.process == p)
    }

    pub(super) fn signal(p: Process, signal: i32) {
        if seen(p.pid).is_some_and(|s| s.process == p) {
            unsafe {
                libc::kill(p.pid as libc::pid_t, signal);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    fn run(script: &str, mark: &str) -> Child {
        use std::os::unix::process::CommandExt;
        let mut command = Command::new("/bin/bash");
        command
            .args(["-c", script])
            .env(MARK, mark)
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        unsafe {
            command.pre_exec(crate::shell::new_session);
        }
        command.spawn().unwrap()
    }

    fn alive(pid: u32) -> bool {
        system::seen(pid).is_some_and(|s| !s.dead)
    }

    fn noted(file: &std::path::Path) -> u32 {
        for _ in 0..500 {
            if let Ok(pid) = std::fs::read_to_string(file)
                .unwrap_or_default()
                .trim()
                .parse()
            {
                return pid;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{} was never written", file.display());
    }

    // Leaves its group, its session and its parent, as a program that goes into the background does.
    #[cfg(target_os = "linux")]
    fn detached(file: &std::path::Path) -> String {
        format!(
            "perl -MPOSIX -e 'exit if fork; POSIX::setsid(); exit if fork; exec @ARGV' /bin/bash -c 'echo $$ > {}; while :; do sleep 1; done'",
            file.display()
        )
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_process_that_left_its_group_and_parent_ends_and_one_from_elsewhere_stays() {
        let dir = tempfile::tempdir().unwrap();
        let (file, other) = (dir.path().join("pid"), dir.path().join("other"));
        let mut agent = run(&format!("{}; sleep 60", detached(&file)), "this-turn");
        let mut stranger = run(&detached(&other), "another-turn");
        let started = Started::new(Some(agent.id()), "this-turn");
        let (left, theirs) = (noted(&file), noted(&other));
        started.end();
        assert!(!alive(left) && !alive(agent.id()));
        assert!(alive(theirs), "it was started by something else");
        system::signal(system::seen(theirs).unwrap().process, libc::SIGKILL);
        let _ = (agent.wait(), stranger.wait());
    }

    #[test]
    fn a_process_without_the_mark_is_known_once_it_was_seen_beside_its_parent() {
        let dir = tempfile::tempdir().unwrap();
        let (file, go) = (dir.path().join("pid"), dir.path().join("go"));
        let script = format!(
            "set -m; env -i /bin/bash -c 'echo $$ > {}; while :; do /bin/sleep 1; done' & while [ ! -e {} ]; do sleep 0.02; done; kill -9 $$",
            file.display(),
            go.display()
        );
        let mut agent = run(&script, "seen-turn");
        let started = Started::new(Some(agent.id()), "seen-turn");
        let left = noted(&file);
        started.look();
        std::fs::write(&go, "").unwrap();
        agent.wait().unwrap();
        assert!(alive(left), "it outlives its parent");
        started.end();
        assert!(!alive(left));
    }

    #[test]
    fn a_number_given_to_another_process_is_left_alone() {
        let mut other = run("sleep 60", "nobody");
        let real = system::seen(other.id()).unwrap().process;
        let earlier = Process {
            pid: real.pid,
            began: real.began - 1,
        };
        let started = Started {
            mark: format!("{MARK}=gone"),
            leader: Some(earlier),
            known: Mutex::new(Known {
                processes: HashSet::from([earlier]),
                ..Known::default()
            }),
        };
        started.end();
        system::signal(earlier, libc::SIGKILL);
        assert!(alive(real.pid), "the same number is not the same process");
        other.kill().unwrap();
        other.wait().unwrap();
    }
}
