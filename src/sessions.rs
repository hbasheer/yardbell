use crate::agents::Agent;
use crate::config::{HostTerminal, Machine};
use crate::journal::{self, Journal};
use crate::moment::{self, Look};
use crate::shell::{expand_home, login_shell, quote, without_shell_noise, Duration, Runner};
use crate::ssh::Ssh;
use crate::turns::{self, Turn};
use crate::viewers::Plan;
use rand::Rng;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

const ACTION_TIMEOUT: Duration = Duration::from_secs(10);

pub fn session_name(machine: &str, ticket: &str, folder: &str) -> String {
    let base = if ticket == "-" { folder } else { ticket };
    format!("{machine}-{base}")
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

// A pipeline run's sessions carry its id in their names, so a name it remembers can never be a
// session someone else started later.
pub fn tagged(ticket: &str, folder_label: &str, tag: &str) -> String {
    match (tag, ticket) {
        ("", _) => ticket.to_string(),
        (_, "-") => format!("{folder_label}-{tag}"),
        _ => format!("{ticket}-{tag}"),
    }
}

// Claude Code keeps each session's transcript under a folder named after its working directory.
pub fn transcript_lines_command(path: &str, needle: &str) -> String {
    format!(
        "d=\"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}/projects/$(printf %s {} | sed 's/[^a-zA-Z0-9]/-/g')\"; \
         cd \"$d\" 2>/dev/null || exit 0; \
         ls -t -- *.jsonl 2>/dev/null | head -n 8 | sed '1!G;h;$!d' | while IFS= read -r f; do \
         grep -F -h -e {} -- \"$f\" | tail -n 3; done; true",
        quote(path),
        quote(needle)
    )
}

pub const STEP_TRANSCRIPT_MAX: usize = 16 * 1024 * 1024;
pub const STEP_TRANSCRIPT_FILE: &str = "@@file ";
pub const STEP_TRANSCRIPT_SKIPPED: &str = "@@skipped";
const STEP_TRANSCRIPT_LINE_MAX: usize = 200_000;
const STEP_TRANSCRIPT_WAIT: Duration = Duration::from_secs(30);

// Every transcript in the step's folder that holds one of its markers, named first by the files
// the run counted tokens in, else by the newest in the folder. Only conversation lines leave the
// machine; one too long to send back is named, not sent.
pub fn step_transcript_command(path: &str, names: &[String], needles: &[String]) -> String {
    let needles: Vec<String> = needles.iter().map(|n| format!("-e {}", quote(n))).collect();
    let names: Vec<String> = names.iter().map(|n| quote(n)).collect();
    format!(
        "d=\"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}/projects/$(printf %s {} | sed 's/[^a-zA-Z0-9]/-/g')\"; \
         cd \"$d\" 2>/dev/null || exit 0; \
         one() {{ [ -f \"$1\" ] && [ ! -L \"$1\" ] && grep -q -F {needles} -- \"$1\" || return 1; \
         printf '%s%s\\n' {} \"$1\"; grep -E '\"type\":\"(user|assistant)\"' -- \"$1\" | \
         awk -v skip={} '{{ if (length($0) < {}) print; else print skip }}'; }}; \
         {{ found=0; set -- {}; for f in \"$@\"; do one \"$f\" && found=1; done; \
         if [ $found = 0 ]; then for f in $(ls -tr -- *.jsonl 2>/dev/null | tail -n 32); do one \"$f\"; done; fi; }} \
         | head -c {}; true",
        quote(path),
        quote(STEP_TRANSCRIPT_FILE),
        quote(STEP_TRANSCRIPT_SKIPPED),
        STEP_TRANSCRIPT_LINE_MAX,
        names.join(" "),
        STEP_TRANSCRIPT_MAX,
        needles = needles.join(" "),
    )
}

pub const RESULT_FOLDER: &str = "yardbell-result";
pub const RESULT_FILE_MAX: usize = 64 * 1024;

// The agent writes this file, so it is not followed through a link, and a pipe would never end.
// One byte over the limit comes back, so a file that is too long can be told from one that fits.
pub fn result_file_command(path: &str, name: &str) -> String {
    format!(
        "cd {} 2>/dev/null || exit 0; \
         f=$(git rev-parse --git-path {} 2>/dev/null) || exit 0; \
         if [ -L \"${{f%/*}}\" ] || [ -L \"$f\" ] || [ ! -f \"$f\" ]; then exit 0; fi; \
         head -c {} -- \"$f\" 2>/dev/null; true",
        quote(path),
        quote(&format!("{RESULT_FOLDER}/{name}")),
        RESULT_FILE_MAX + 1
    )
}

// Only the files named, and the folder once it is empty, so another run's stay.
pub fn remove_result_files_command(path: &str, names: &[String]) -> String {
    let files: Vec<String> = names
        .iter()
        .map(|name| format!("\"$d\"/{}", quote(name)))
        .collect();
    format!(
        "cd {} 2>/dev/null || exit 0; \
         d=$(git rev-parse --git-path {RESULT_FOLDER} 2>/dev/null) || exit 0; \
         if [ -L \"$d\" ] || [ ! -d \"$d\" ]; then exit 0; fi; \
         rm -f -- {} 2>/dev/null; rmdir -- \"$d\" 2>/dev/null; true",
        quote(path),
        files.join(" ")
    )
}

// What each of this run's transcripts used, and the agents those sessions started: numbers and
// file names only. Claude Code writes one line per content block of a reply, each with the reply's
// usage, so a reply is counted once by its id, and a resumed session that copied it stays once.
const TOKEN_LINES_AWK: &str = r#"
function after(line, key,   at) {
  while ((at = index(line, key)) > 0) line = substr(line, at + length(key));
  return line;
}
function number(text, name) {
  if (!match(text, "\"" name "\":[0-9]+")) return 0;
  return substr(text, RSTART + length(name) + 3, RLENGTH - length(name) - 3) + 0;
}
function largest(have, n) { return n > have ? n : have; }
BEGIN { for (i = 1; i < ARGC; i++) file[ARGV[i]] = 1; }
index($0, "\"type\":\"assistant\"") && index($0, "\"usage\":{") && match($0, /"id":"msg_[^"]*"/) {
  id = substr($0, RSTART, RLENGTH);
  usage = after($0, "\"usage\":{");
  if (!(id in home)) home[id] = FILENAME;
  input[id] = largest(input[id], number(usage, "input_tokens"));
  write[id] = largest(write[id], number(usage, "cache_creation_input_tokens"));
  read[id] = largest(read[id], number(usage, "cache_read_input_tokens"));
  output[id] = largest(output[id], number(usage, "output_tokens"));
}
END {
  for (id in home) {
    f = home[id]; a[f] += input[id]; b[f] += write[id]; c[f] += read[id]; d[f] += output[id];
  }
  for (f in file) printf "%.0f %.0f %.0f %.0f %s\n", a[f], b[f], c[f], d[f], f;
}"#;

// `/clear` gives the running agent a new session id and a new transcript, with nothing in it that
// names the old one. Claude Code keeps the current id in sessions/<pid>.json, so a live session
// whose current transcript holds none of the run's markers has moved. Only the id's hexadecimal
// characters leave the file, and that transcript is named, never read for numbers: the id alone
// cannot tell /clear from /resume, and a resumed transcript holds another session's tokens.
pub fn token_lines_command(path: &str, markers: &[String], pids: &[u32]) -> String {
    let needles: Vec<String> = markers.iter().map(|m| format!("-e {}", quote(m))).collect();
    let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
    format!(
        "c=\"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}\"; d=\"$c/projects/$(printf %s {} | sed 's/[^a-zA-Z0-9]/-/g')\"; \
         cd \"$d\" 2>/dev/null || exit 0; \
         for p in {}; do \
         i=$(sed -n 's/.*\"sessionId\"[[:space:]]*:[[:space:]]*\"\\([0-9a-fA-F-]\\{{1,64\\}}\\)\".*/\\1/p' \"$c/sessions/$p.json\" 2>/dev/null | head -n 1); \
         [ -n \"$i\" ] && [ -f \"$i.jsonl\" ] || continue; \
         grep -q -F {needles} -- \"$i.jsonl\" || echo \"moved $i.jsonl\"; done; \
         set --; for f in $(ls -t -- *.jsonl 2>/dev/null | head -n 16); do \
         grep -q -F {needles} -- \"$f\" || continue; set -- \"$@\" \"$f\"; \
         for s in $(find \"${{f%.jsonl}}/subagents\" -name '*.jsonl' 2>/dev/null); do set -- \"$@\" \"$s\"; done; done; \
         [ $# -gt 0 ] || exit 0; awk {} \"$@\"",
        quote(path),
        pids.join(" "),
        quote(TOKEN_LINES_AWK),
        needles = needles.join(" "),
    )
}

// Whose transcript to read: a running session's, or the one a session wrote that ended by then.
#[derive(Clone, Copy)]
pub enum Ran<'a> {
    Now(u32),
    Until(&'a str),
}

const WORK_LINE_MAX: usize = 1_000_000;
const NEWEST_LINES_AWK: &str = r#"
length($0) < longest {
  size += length($0) + 1; kept += length($0) + 1; line[++last] = $0;
  while (kept > most) { kept -= length(line[++first]) + 1; delete line[first]; }
}
END { printf "%.0f%s\n", size, own; for (i = first + 1; i <= last; i++) print line[i]; }"#;

// The size of what Insights reads in a transcript, then those lines, the newest 4 MB of them.
// Results of tools are most of a transcript and pictures most of a message, and neither is sent.
// Claude Code keeps a running session's id in sessions/<pid>.json, which says which transcript is
// its own; without that file it is the newest one in the folder.
pub fn work_lines_command(path: &str, ran: Ran) -> String {
    let folder = format!(
        "cd \"$c/projects/$(printf %s {} | sed 's/[^a-zA-Z0-9]/-/g')\" 2>/dev/null || exit 0;",
        quote(path)
    );
    let find = match ran {
        Ran::Now(pid) => format!(
            "i=$(sed -n 's/.*\"sessionId\"[[:space:]]*:[[:space:]]*\"\\([0-9a-fA-F-]\\{{1,64\\}}\\)\".*/\\1/p' \"$c/sessions/{pid}.json\" 2>/dev/null | head -n 1); \
             if [ -n \"$i\" ]; then own=' own'; f=$(ls -- \"$c\"/projects/*/\"$i.jsonl\" 2>/dev/null | head -n 1); \
             [ -n \"$f\" ] || {{ echo \"0$own\"; exit 0; }}; \
             else {folder} f=$(ls -t -- *.jsonl 2>/dev/null | head -n 1); fi"
        ),
        Ran::Until(end) => format!(
            "{folder} f=$(for g in $(ls -t -- *.jsonl 2>/dev/null); do \
             t=$(grep -m 1 -o '\"timestamp\":\"[^\"]*\"' -- \"$g\" | head -n 1 | cut -d '\"' -f 4); \
             [ -n \"$t\" ] && expr \"$t\" '<=' {} >/dev/null && {{ echo \"$g\"; break; }}; done)",
            quote(end)
        ),
    };
    format!(
        "export LC_ALL=C; c=\"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}\"; own=''; {find}; [ -n \"$f\" ] || exit 0; \
         grep -F -e '\"type\":\"user\"' -e '\"type\":\"assistant\"' -e '\"type\":\"ai-title\"' -e '\"type\":\"queued_command\"' -- \"$f\" \
         | grep -v -F '\"type\":\"tool_result\"' \
         | sed -e 's|\"data\":\"[A-Za-z0-9+/=]*\"|\"data\":\"\"|g' -e 's|\"signature\":\"[A-Za-z0-9+/=]*\"|\"signature\":\"\"|g' \
         | awk -v own=\"$own\" -v longest={WORK_LINE_MAX} -v most={} {}",
        crate::insights::work::READ_WHOLE,
        quote(NEWEST_LINES_AWK),
    )
}

#[derive(Clone, Copy)]
pub enum Start<'a> {
    New,
    Resume,
    ResumeId(&'a str),
    Task(&'a str),
}

pub struct Launch<'a> {
    pub folder_path: &'a str,
    pub ticket: &'a str,
    pub folder_label: &'a str,
    pub agent: &'a Agent,
    pub start: Start<'a>,
    pub mcp_config: Option<&'a str>,
    pub read_only: bool,
    pub fence: Option<Fence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    pub protect_main: bool,
}

impl Fence {
    // Letting agents merge is the person's leave for their own agents; the AI never merges, and
    // a push to main would land its work without a pull request.
    pub fn for_folder(
        pulls: &crate::config::PullRequests,
        label: &str,
        path: &str,
        ai: bool,
    ) -> Option<Fence> {
        if pulls.agents_merge && !ai {
            return None;
        }
        let folders = [label.to_string(), path.to_string()];
        Some(Fence {
            protect_main: ai
                || pulls
                    .protect_main
                    .iter()
                    .any(|glob| crate::dispatch::folder_matches(glob, &folders)),
        })
    }
}

fn exact(name: &str) -> String {
    format!("={name}")
}

const MAX_WHEELS: u32 = 200;

// Agents draw on tmux's alternate screen, so the browser terminal has no scrollback of its own.
// A program that keeps its own screen and takes the mouse, like Claude Code's full-screen mode,
// leaves tmux no history to scroll, so it gets wheel events instead. Anything else scrolls tmux's
// history in copy mode, and -e leaves copy mode once scrolled back to the bottom.
fn scroll_command(name: &str, lines: i32) -> String {
    let target = quote(&format!("{}:", exact(name)));
    let copy_mode = if lines < 0 {
        format!(
            r"tmux copy-mode -e -t {target} \; send-keys -X -t {target} -N {} scroll-up",
            lines.unsigned_abs()
        )
    } else {
        format!("tmux send-keys -X -t {target} -N {lines} scroll-down")
    };
    let button = if lines < 0 { 64 } else { 65 };
    let wheels = lines.unsigned_abs().min(MAX_WHEELS);
    format!(
        "set -- $(tmux display -p -t {target} '#{{alternate_on}}#{{mouse_any_flag}}#{{mouse_sgr_flag}} #{{pane_height}}'); \
         if [ \"$1\" = 111 ]; then \
         r=$(( ${{2:-2}} / 2 )); w=''; i=0; \
         while [ $i -lt {wheels} ]; do w=\"$w$(printf '\\033[<{button};1;%sM' \"$r\")\"; i=$((i+1)); done; \
         tmux send-keys -t {target} -l \"$w\"; \
         else {copy_mode}; fi"
    )
}

pub(crate) fn installed_script(agents: &[Agent]) -> String {
    let mut script = String::new();
    for agent in agents {
        let program = agent.command.split_whitespace().next().unwrap_or_default();
        script.push_str(&format!(
            "command -v {} >/dev/null 2>&1 && echo {}; ",
            quote(program),
            quote(&format!("agent {}", agent.name))
        ));
    }
    script.push_str("true");
    script
}

fn size_command(name: &str, plan: &Plan) -> String {
    let session = quote(&format!("{}:", exact(name)));
    let flags = plan
        .owner
        .iter()
        .map(|id| (id, "!ignore-size"))
        .chain(plan.ignored.iter().map(|id| (id, "ignore-size")));
    let mut script = String::new();
    for (id, flag) in flags {
        script.push_str(&format!(
            "c=$(tmux list-clients -F '#{{client_pid}} #{{client_name}}' | awk -v p=\"$(tmux show -qv -t {session} @yb_{id})\" '$1 == p {{print $2}}'); \
             [ -n \"$c\" ] && tmux refresh-client -t \"$c\" -f '{flag}'; "
        ));
    }
    script.push_str("true");
    script
}

pub fn applescript(term: HostTerminal, argv: &[String]) -> Option<String> {
    let cmd: Vec<String> = argv.iter().map(|a| quote(a)).collect();
    let cmd = cmd.join(" ").replace('\\', "\\\\").replace('"', "\\\"");
    match term {
        HostTerminal::Iterm2 => Some(format!(
            r#"tell application "iTerm2" to create window with default profile command "{cmd}""#
        )),
        HostTerminal::Terminal => Some(format!(
            r#"tell application "Terminal" to do script "{cmd}""#
        )),
        HostTerminal::None => None,
    }
}

// tmux new succeeds even when the agent's command is missing or exits at once, and the
// session is then gone before anyone attaches, so both cases are checked here.
// env goes in front of the agent's command inside tmux, and is not taken for the program.
fn start_script(
    m: &Machine,
    name: &str,
    folder_path: &str,
    env: &str,
    run: &str,
    agent: &Agent,
) -> String {
    let program = run.split_whitespace().next().unwrap_or_default();
    let missing = quote(&format!(
        "{} is not installed on {}",
        agent.display(),
        m.name
    ));
    let stopped = quote(&format!(
        "{} stopped as soon as it started on {}",
        agent.display(),
        m.name
    ));
    let name = quote(name);
    format!(
        "command -v {} >/dev/null 2>&1 || {{ echo {missing} >&2; exit 127; }}; \
         n={name}; i=2; \
         while tmux has-session -t \"=$n\" 2>/dev/null; do n={name}-$i; i=$((i+1)); done; \
         {}; \
         {}; \
         tmux new -d -s \"$n\" -c {} {} || exit $?; \
         sleep 1; \
         tmux has-session -t \"=$n\" 2>/dev/null || {{ echo {stopped} >&2; exit 1; }}; \
         echo \"$n\"",
        quote(program),
        turns::clear_script(),
        crate::fence::clear_script(),
        quote(folder_path),
        turns::start_word(agent, &format!("{env}{run}")),
    )
}

// The config holds MCP servers' tokens, so it goes on stdin into a file only the account can
// read, never on a command line, which ps shows to every account. Named after its contents, so
// sessions with the same servers share a file and two Yardbell servers never overwrite each
// other's. Every start rewrites it, and files from an older config go after 30 days.
fn mcp_config_script(config: &str) -> String {
    let mut hasher = DefaultHasher::new();
    config.hash(&mut hasher);
    format!(
        "umask 077; d=\"${{XDG_CACHE_HOME:-$HOME/.cache}}/yardbell/mcp\"; f=\"$d/mcp-{:016x}.json\"; \
         {{ mkdir -p \"$d\" && chmod 700 \"$d\" && cat > \"$f.$$\" && mv -f \"$f.$$\" \"$f\"; }} || {{ rm -f \"$f.$$\"; exit 1; }}; \
         find \"$d\" -name 'mcp-*.json' -mtime +30 -exec rm -f '{{}}' + 2>/dev/null; \
         echo \"$f\"",
        hasher.finish()
    )
}

const TASKS: &str = "$HOME/.cache/yardbell/tasks";

// tmux refuses a command line of about 16 KB, and a task that quotes a ticket with its comments
// can be longer, so the task reaches the machine on stdin, in a file only the account can read.
fn task_script(id: &str) -> String {
    format!(
        "umask 077; d=\"{TASKS}\"; f=\"$d/{id}\"; \
         {{ mkdir -p \"$d\" && chmod 700 \"$d\" && cat > \"$f\"; }} || {{ rm -f \"$f\"; exit 1; }}; \
         find \"$d\" -type f -mtime +1 -exec rm -f '{{}}' + 2>/dev/null; true"
    )
}

fn task_name() -> String {
    let id: String = rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(8)
        .map(|b| char::from(b).to_ascii_lowercase())
        .collect();
    format!("task-{id}")
}

fn read_task(id: &str) -> String {
    format!("\"$(cat \"{TASKS}/{id}\" && rm -f \"{TASKS}/{id}\")\"")
}

// What is typed can be sensitive, so it reaches tmux on stdin through a buffer of its own instead
// of on a command line, which ps shows to every account on the machine. Copy mode would take the
// keys as commands, so it is left first. The paste is bracketed when the program asked for that,
// so its lines arrive as one input, and -r keeps them as typed; Enter then sends it.
fn send_script(name: &str) -> String {
    paste_script(name, true)
}

// The bytes that end a bracketed paste would turn the rest of a text into keys, and a log or a
// review comment can hold them.
fn typeable(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

pub(crate) fn paste_script(name: &str, enter: bool) -> String {
    let target = quote(&format!("{}:", exact(name)));
    let paste = format!(
        "tmux send-keys -X -t {target} cancel </dev/null 2>/dev/null; b=yardbell-send-$$; \
         tmux load-buffer -b \"$b\" - && tmux paste-buffer -d -p -r -b \"$b\" -t {target} </dev/null \
         || {{ tmux delete-buffer -b \"$b\" </dev/null 2>/dev/null; exit 1; }}"
    );
    if !enter {
        return paste;
    }
    format!("{paste}; sleep 0.2; tmux send-keys -t {target} Enter </dev/null")
}

pub const UPLOAD_ROOT: &str = "/tmp/yardbell-uploads";

// /tmp is shared by every account on the machine, so a folder there that someone else made, or
// a link planted in its place, is refused rather than written into.
pub fn upload_script(folder: &str, file: &str) -> String {
    let base = quote(UPLOAD_ROOT);
    let dir = quote(&format!("{UPLOAD_ROOT}/{folder}"));
    let file = quote(file);
    format!(
        "umask 077; b={base}; d={dir}; mkdir -p \"$d\" || exit 1; \
         for p in \"$b\" \"$d\"; do if [ -L \"$p\" ] || [ ! -O \"$p\" ]; then echo \"$p belongs to someone else\" >&2; exit 1; fi; done; \
         f=\"$d\"/$(date +%s)-{file}; t=\"$f.part\"; \
         cat >\"$t.b64\" && {{ base64 -d <\"$t.b64\" >\"$t\" 2>/dev/null || base64 -D <\"$t.b64\" >\"$t\"; }} \
         && mv \"$t\" \"$f\" && rm -f \"$t.b64\" && printf '%s\\n' \"$f\" \
         || {{ rm -f \"$t\" \"$t.b64\"; echo 'the file could not be written' >&2; exit 1; }}"
    )
}

pub struct Sessions {
    runner: Arc<dyn Runner>,
    ssh: Ssh,
    journal: Journal,
    pub drafts: crate::takeover::Drafts,
}

impl Sessions {
    pub fn new(runner: Arc<dyn Runner>, ssh: Ssh) -> Sessions {
        Sessions {
            runner,
            ssh,
            journal: Journal::default(),
            drafts: crate::takeover::Drafts::default(),
        }
    }

    pub fn with_journal(mut self, journal: Journal) -> Sessions {
        self.journal = journal;
        self
    }

    pub async fn create(&self, m: &Machine, launch: Launch<'_>) -> Result<String, String> {
        let Launch {
            folder_path,
            ticket,
            folder_label,
            agent,
            start,
            mcp_config,
            read_only,
            fence,
        } = launch;
        let name = session_name(&m.name, ticket, folder_label);
        let task = task_name();
        let mut run = match start {
            Start::New => agent.command.clone(),
            Start::Resume => agent.resume.clone(),
            Start::ResumeId(id) => format!("{} --resume {}", agent.command, quote(id)),
            Start::Task(_) => agent.with_task(&read_task(&task))?,
        };
        // --disallowed-tools and --mcp-config take several values, so they go after the task or
        // they would swallow it.
        if let Some(flags) = agent.read_only_flags().filter(|_| read_only) {
            run = format!("{run} {flags}");
        }
        if let Some(config) = mcp_config {
            let file = self.write_mcp_config(m, config).await?;
            run = format!("{run} --mcp-config {}", quote(&file));
        }
        let env = match fence {
            Some(fence) => {
                let folder = self.install_fence(m).await?;
                format!("{} ", crate::fence::prefix(&folder, fence.protect_main))
            }
            None => String::new(),
        };
        if let Start::Task(prompt) = start {
            self.write_task(m, &task, prompt).await?;
        }
        let script = start_script(m, &name, folder_path, &env, &run, agent);
        let out = self.output(m, &login_shell(&script)).await?;
        let started = out.lines().map(str::trim).rfind(|line| !line.is_empty());
        let name = started.map_or(name, str::to_string);
        self.drafts.forget(&m.name, &name);
        Ok(name)
    }

    async fn write_task(&self, m: &Machine, id: &str, task: &str) -> Result<(), String> {
        self.output_with_input(m, &task_script(id), Some(task.to_string()))
            .await
            .map(|_| ())
            .map_err(|e| match e.trim() {
                "" => format!("cannot write the task on {}", m.name),
                e => format!("cannot write the task on {}: {e}", m.name),
            })
    }

    async fn install_fence(&self, m: &Machine) -> Result<String, String> {
        let failed = format!(
            "cannot put the merge fence on {}, so the session did not start",
            m.name
        );
        let out = self
            .output_with_input(
                m,
                &crate::fence::install_script(),
                Some(crate::fence::SCRIPT.to_string()),
            )
            .await
            .map_err(|e| match e.trim() {
                "" => failed.clone(),
                e => format!("{failed}: {e}"),
            })?;
        out.lines()
            .map(str::trim)
            .rfind(|line| line.starts_with('/'))
            .map(str::to_string)
            .ok_or(failed)
    }

    async fn write_mcp_config(&self, m: &Machine, config: &str) -> Result<String, String> {
        let failed = format!("cannot write the MCP config on {}", m.name);
        let out = self
            .output_with_input(m, &mcp_config_script(config), Some(config.to_string()))
            .await
            .map_err(|e| match e.trim() {
                "" => failed.clone(),
                e => format!("{failed}: {e}"),
            })?;
        out.lines()
            .map(str::trim)
            .rfind(|line| line.starts_with('/'))
            .map(str::to_string)
            .ok_or(failed)
    }

    pub async fn stop(&self, m: &Machine, name: &str) -> Result<(), String> {
        self.exec(m, &format!("tmux kill-session -t {}", quote(&exact(name))))
            .await?;
        self.drafts.forget(&m.name, name);
        self.journal
            .record(journal::sessions::stopped(&m.name, name));
        Ok(())
    }

    pub async fn open_shell(&self, m: &Machine) -> Result<String, String> {
        let name = session_name(&m.name, "-", "shell");
        let cmd = format!(
            "{}; tmux has-session -t {} 2>/dev/null || tmux new -d -s {} -c \"$p\"",
            expand_home(&m.root),
            quote(&exact(&name)),
            quote(&name)
        );
        self.exec(m, &cmd).await.map(|_| name)
    }

    // Runs an install in a session of its own, so the person sees it, answers what it asks and the
    // shell stays open afterwards.
    pub async fn run_install(
        &self,
        m: &Machine,
        agent: &str,
        command: &str,
    ) -> Result<String, String> {
        let name = session_name(&m.name, "-", &format!("install-{agent}"));
        let script = format!(
            "echo {shown}; {command}; status=$?; echo; if [ $status -eq 0 ]; then echo 'Installed. You can close this tab.'; else echo \"The install ended with exit code $status.\"; fi; exec bash -l",
            shown = quote(&format!("$ {command}"))
        );
        let cmd = format!(
            "{}; tmux kill-session -t {} 2>/dev/null; tmux new -d -s {} -c \"$p\" {}",
            expand_home(&m.root),
            quote(&exact(&name)),
            quote(&name),
            quote(&format!("bash -lc {}", quote(&script)))
        );
        self.drafts.forget(&m.name, &name);
        self.exec(m, &cmd).await.map(|_| name)
    }

    pub async fn stop_pid(&self, m: &Machine, pid: u32) -> Result<(), String> {
        // An agent suspended with Ctrl+Z only acts on SIGTERM once it is continued.
        let cmd = format!(
            "kill {pid} 2>/dev/null; kill -CONT {pid} 2>/dev/null; i=0; while [ $i -lt 32 ]; do kill -0 {pid} 2>/dev/null || exit 0; sleep 0.25; i=$((i+1)); done; echo 'the agent is still running after 8 seconds' >&2; exit 1"
        );
        self.exec(m, &cmd).await
    }

    pub async fn read(&self, m: &Machine, name: &str, lines: u32) -> Result<String, String> {
        self.output(
            m,
            &format!(
                "tmux capture-pane -p -J -t {} -S -{lines}",
                quote(&format!("{}:", exact(name)))
            ),
        )
        .await
    }

    pub async fn turn(&self, m: &Machine, name: &str) -> Option<Turn> {
        self.last_turn(m, name).await.ok().flatten()
    }

    // An error when the machine did not answer, so that is not taken for a turn without a report.
    pub async fn last_turn(&self, m: &Machine, name: &str) -> Result<Option<Turn>, String> {
        let out = self.output(m, &turns::read_command(name)).await?;
        Ok(turns::parse(&out))
    }

    pub async fn is_gone(&self, m: &Machine, name: &str) -> bool {
        let there = format!("tmux has-session -t {}", quote(&exact(name)));
        self.output(m, &format!("{there} 2>/dev/null || echo gone"))
            .await
            .is_ok_and(|out| out.trim() == "gone")
    }

    pub async fn transcript_lines(&self, m: &Machine, path: &str, needle: &str) -> Option<String> {
        self.output(m, &transcript_lines_command(path, needle))
            .await
            .ok()
    }

    pub async fn step_transcript(
        &self,
        m: &Machine,
        path: &str,
        names: &[String],
        needles: &[String],
    ) -> Result<String, String> {
        let cmd = step_transcript_command(path, names, needles);
        self.script(m, &cmd, STEP_TRANSCRIPT_WAIT).await
    }

    pub async fn result_file(&self, m: &Machine, path: &str, name: &str) -> Option<String> {
        self.output(m, &result_file_command(path, name)).await.ok()
    }

    pub async fn remove_result_files(
        &self,
        m: &Machine,
        path: &str,
        names: &[String],
    ) -> Result<(), String> {
        self.exec(m, &remove_result_files_command(path, names))
            .await
    }

    pub async fn token_lines(
        &self,
        m: &Machine,
        path: &str,
        markers: &[String],
        pids: &[u32],
    ) -> Option<String> {
        self.output(m, &token_lines_command(path, markers, pids))
            .await
            .ok()
    }

    pub async fn work_lines(&self, m: &Machine, path: &str, ran: Ran<'_>) -> Option<String> {
        self.script(m, &work_lines_command(path, ran), STEP_TRANSCRIPT_WAIT)
            .await
            .ok()
    }

    pub async fn script(&self, m: &Machine, cmd: &str, wait: Duration) -> Result<String, String> {
        let out = self.runner.run(self.ssh.command(m, cmd), None, wait).await;
        if out.ok() {
            return Ok(out.stdout);
        }
        if out.timed_out {
            return Err(format!("{} did not answer in time", m.name));
        }
        Err(without_shell_noise(&out.stderr))
    }

    pub async fn send(&self, m: &Machine, name: &str, text: &str) -> Result<(), String> {
        self.output_with_input(m, &send_script(name), Some(typeable(text)))
            .await
            .map(|_| ())
    }

    pub async fn look(&self, m: &Machine, name: &str, pid: u32) -> Option<Look> {
        let out = self.output(m, &moment::look_command(name, pid)).await;
        moment::parse(pid, &out.ok()?)
    }

    // Types the text only when the session is still as the look saw it, and says whether it did.
    pub async fn send_as_seen(
        &self,
        m: &Machine,
        name: &str,
        text: &str,
        look: &Look,
        same_screen: bool,
    ) -> Result<bool, String> {
        let script = moment::send_script(name, look, same_screen);
        self.output_with_input(m, &script, Some(typeable(text)))
            .await
            .map(|out| moment::was_sent(&out))
    }

    // Types the keys only while the screen is still as the look saw it, and says whether it did.
    pub async fn keys_as_seen(
        &self,
        m: &Machine,
        name: &str,
        keys: &str,
        look: &Look,
    ) -> Result<bool, String> {
        let out = self.output(m, &moment::keys_script(name, look, keys)).await;
        out.map(|out| moment::was_sent(&out))
    }

    // Text pasted into the prompt, left there for the user to finish unless `enter` sends it.
    pub async fn paste(
        &self,
        m: &Machine,
        name: &str,
        text: &str,
        enter: bool,
    ) -> Result<(), String> {
        self.output_with_input(m, &paste_script(name, enter), Some(typeable(text)))
            .await
            .map(|_| ())
    }

    // Keys typed as they are, without Enter, for picking an agent's numbered choice.
    pub async fn send_keys(&self, m: &Machine, name: &str, keys: &str) -> Result<(), String> {
        let target = quote(&format!("{}:", exact(name)));
        self.exec(m, &format!("tmux send-keys -t {target} -l {}", quote(keys)))
            .await
    }

    // The file arrives as base64 on stdin and is written on the session's machine; the path it
    // landed at comes back.
    pub async fn upload(
        &self,
        m: &Machine,
        folder: &str,
        file: &str,
        base64: String,
    ) -> Result<String, String> {
        let out = self
            .output_with_input(m, &upload_script(folder, file), Some(base64))
            .await?;
        out.lines()
            .rev()
            .find(|l| l.starts_with('/'))
            .map(str::to_string)
            .ok_or_else(|| format!("{} did not say where the file went", m.name))
    }

    pub async fn scroll(&self, m: &Machine, name: &str, lines: i32) -> Result<(), String> {
        self.exec(m, &scroll_command(name, lines)).await
    }

    pub async fn leave_copy_mode(&self, m: &Machine, name: &str) -> Result<(), String> {
        let target = quote(&format!("{}:", exact(name)));
        let cmd = format!("tmux send-keys -X -t {target} cancel 2>/dev/null || true");
        self.exec(m, &cmd).await
    }

    async fn exec(&self, m: &Machine, cmd: &str) -> Result<(), String> {
        self.output(m, cmd).await.map(|_| ())
    }

    async fn output(&self, m: &Machine, cmd: &str) -> Result<String, String> {
        self.output_with_input(m, cmd, None).await
    }

    async fn output_with_input(
        &self,
        m: &Machine,
        cmd: &str,
        input: Option<String>,
    ) -> Result<String, String> {
        let out = self
            .runner
            .run(self.ssh.command(m, cmd), input, ACTION_TIMEOUT)
            .await;
        if out.ok() {
            return Ok(out.stdout);
        }
        if out.timed_out {
            return Err(format!("{} did not answer in time", m.name));
        }
        Err(without_shell_noise(&out.stderr))
    }

    pub fn attach_argv(&self, m: &Machine, name: &str) -> Vec<String> {
        // The browser terminal is always UTF-8, but ssh and login services often start without
        // a locale, and tmux then draws "_" for every non-ASCII character unless told with -u.
        if m.is_local() {
            return [
                "tmux",
                "-u",
                "-T",
                "clipboard",
                "attach",
                "-t",
                &exact(name),
                ";",
                "set-option",
                "-w",
                "window-size",
                "latest",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
        }
        let remote = format!(
            r"tmux -u -T clipboard attach -t {} \; set-option -w window-size latest",
            quote(&exact(name))
        );
        self.ssh.tty_command(m, &remote)
    }

    // The client records its own process id first: exec keeps it, so the server can later find
    // this viewer among the session's tmux clients, also through ssh.
    pub fn viewer_argv(&self, m: &Machine, name: &str, viewer: &str) -> Vec<String> {
        let session = quote(&format!("{}:", exact(name)));
        let script = format!(
            r#"tmux set -q -t {session} @yb_{viewer} "$$"; exec tmux -u -T clipboard attach -t {session} \; set-option -w window-size latest"#
        );
        self.ssh.tty_command(m, &script)
    }

    pub async fn installed_agents(
        &self,
        m: &Machine,
        agents: &[Agent],
    ) -> Result<Vec<String>, String> {
        let out = self
            .output(m, &login_shell(&installed_script(agents)))
            .await?;
        Ok(out
            .lines()
            .filter_map(|line| line.trim().strip_prefix("agent "))
            .map(str::to_string)
            .collect())
    }

    pub async fn claude_models(
        &self,
        m: &Machine,
        program: &str,
    ) -> Result<Vec<crate::models::Model>, String> {
        let script = login_shell(&crate::models::claude_list_script(program));
        let out = self
            .output_with_input(
                m,
                &script,
                Some(format!("{}\n", crate::models::CLAUDE_LIST_REQUEST)),
            )
            .await?;
        Ok(crate::models::parse_claude_models(&out))
    }

    pub async fn size_viewers(&self, m: &Machine, name: &str, plan: &Plan) -> Result<(), String> {
        self.exec(m, &size_command(name, plan)).await
    }

    pub async fn forget_viewer(&self, m: &Machine, name: &str, viewer: &str) -> Result<(), String> {
        let session = quote(&format!("{}:", exact(name)));
        self.exec(
            m,
            &format!("tmux set -qu -t {session} @yb_{viewer} 2>/dev/null || true"),
        )
        .await
    }

    pub async fn open_on_host(&self, term: HostTerminal, argv: &[String]) -> Result<(), String> {
        let unavailable = || "not available on this host".to_string();
        if !cfg!(target_os = "macos") {
            return Err(unavailable());
        }
        let script = applescript(term, argv).ok_or_else(unavailable)?;
        let out = self
            .runner
            .run(
                vec!["osascript".into(), "-e".into(), script],
                None,
                ACTION_TIMEOUT,
            )
            .await;
        if out.ok() {
            Ok(())
        } else {
            Err(out.stderr.trim().to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::Output;
    use crate::takeover::{text_keys, Key};
    use crate::testing::FakeRunner;

    fn machine(local: bool) -> Machine {
        Machine {
            name: "hp".into(),
            ssh: Some("hp".into()),
            mesh_ip: None,
            port_prefix: if local { None } else { Some(1) },
            root: "/r".into(),
            local,
            workspaces: None,
            mesh: None,
            recent: Vec::new(),
        }
    }

    fn sessions(fake: Arc<FakeRunner>) -> Sessions {
        Sessions::new(fake, Ssh::new(tempfile::tempdir().unwrap().keep()))
    }

    fn run_work_lines(home: &std::path::Path, path: &str, ran: Ran) -> String {
        let out = std::process::Command::new("sh")
            .args(["-c", &work_lines_command(path, ran)])
            .env("HOME", home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn transcripts(home: &std::path::Path) -> std::path::PathBuf {
        let dir = home.join(".claude/projects/-r-app");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn typed(at: &str, text: &str) -> String {
        format!("{{\"isSidechain\":false,\"type\":\"user\",\"message\":{{\"content\":\"{text}\"}},\"timestamp\":\"{at}\"}}\n")
    }

    fn answered(at: &str, text: &str) -> String {
        format!("{{\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}},\"type\":\"assistant\",\"timestamp\":\"{at}\"}}\n")
    }

    fn last_changed(file: &std::path::Path, stamp: &str) {
        std::process::Command::new("touch")
            .args(["-t", stamp])
            .arg(file)
            .status()
            .unwrap();
    }

    #[test]
    fn work_lines_come_from_the_whole_session() {
        let home = tempfile::tempdir().unwrap();
        let dir = transcripts(home.path());
        let result = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"content\":\"{}\"}}]}}}}\n",
            "x".repeat(50_000)
        );
        let queued = "{\"attachment\":{\"type\":\"queued_command\",\"prompt\":\"typed meanwhile\"},\"type\":\"attachment\"}\n";
        let mut text = typed("2026-01-01T10:00:00.000Z", "the first message");
        text.push_str(&result.repeat(100));
        text.push_str("{\"type\":\"api-request-blob\",\"text\":\"a copy of a request\"}\n");
        text.push_str("{\"type\":\"attachment\",\"attachment\":{\"type\":\"todo\"}}\n");
        text.push_str(queued);
        text.push_str("{\"type\":\"ai-title\",\"aiTitle\":\"Its title\"}\n");
        text.push_str(&answered("2026-01-01T10:20:00.000Z", "done"));
        text.push_str(&typed("2026-01-01T10:30:00.000Z", "the second message"));
        std::fs::write(dir.join("a.jsonl"), &text).unwrap();
        let said = run_work_lines(home.path(), "/r/app", Ran::Now(41));
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines.len(), 6, "a size, then one line each: {}", said.len());
        for (line, part) in lines[1..].iter().zip([
            "the first message",
            "typed meanwhile",
            "Its title",
            "done",
            "the second message",
        ]) {
            assert!(line.contains(part), "{part:?} is not in {line}");
        }
        assert!(!said.contains("\"type\":\"tool_result\""));
        let sent: usize = lines[1..].iter().map(|l| l.len() + 1).sum();
        assert_eq!(lines[0], sent.to_string());
        assert_eq!(run_work_lines(home.path(), "/r/none", Ran::Now(41)), "");
    }

    #[test]
    fn a_very_long_session_sends_its_newest_four_megabytes() {
        let home = tempfile::tempdir().unwrap();
        let dir = transcripts(home.path());
        let long = "y".repeat(60_000);
        let text: String = (0..100)
            .map(|n| answered("2026-01-01T10:00:00.000Z", &format!("number {n}. {long}")))
            .collect();
        std::fs::write(dir.join("a.jsonl"), &text).unwrap();
        let said = run_work_lines(home.path(), "/r/app", Ran::Now(41));
        let (size, lines) = said.split_once('\n').unwrap();
        assert_eq!(size, text.len().to_string(), "the size of all of it");
        let most = crate::insights::work::READ_WHOLE as usize;
        assert!(lines.len() <= most && lines.len() > most - 70_000);
        assert!(lines.starts_with('{'), "only whole lines");
        assert!(!lines.contains("number 0.") && lines.contains("number 99."));
    }

    #[test]
    fn a_message_with_a_picture_comes_without_the_picture() {
        let home = tempfile::tempdir().unwrap();
        let dir = transcripts(home.path());
        let picture = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"what is this\"}},{{\"type\":\"image\",\"source\":{{\"type\":\"base64\",\"data\":\"{}==\"}}}}]}}}}\n",
            "iVBOR/w0+".repeat(300_000)
        );
        let thought = format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"thinking\",\"signature\":\"{}\"}}]}}}}\n",
            "Eq+/".repeat(1000)
        );
        std::fs::write(dir.join("a.jsonl"), picture + &thought).unwrap();
        let said = run_work_lines(home.path(), "/r/app", Ran::Now(41));
        assert!(said.contains("what is this"), "{} bytes", said.len());
        assert!(said.len() < 1000, "{} bytes", said.len());
        for line in said.lines().skip(1) {
            serde_json::from_str::<serde_json::Value>(line).unwrap();
        }
    }

    #[test]
    fn a_running_session_is_read_from_its_own_transcript() {
        let home = tempfile::tempdir().unwrap();
        let dir = transcripts(home.path());
        std::fs::write(
            dir.join("aaaa-1111.jsonl"),
            typed("2026-01-01T10:00:00.000Z", "mine"),
        )
        .unwrap();
        last_changed(&dir.join("aaaa-1111.jsonl"), "202601011000");
        std::fs::write(
            dir.join("bbbb-2222.jsonl"),
            typed("2026-01-01T11:00:00.000Z", "of another session"),
        )
        .unwrap();
        let newest = run_work_lines(home.path(), "/r/app", Ran::Now(41));
        assert!(newest.contains("of another session"), "{newest}");
        assert!(!newest.lines().next().unwrap().contains("own"));

        pid_file(home.path(), 41, "aaaa-1111");
        for folder in ["/r/app", "/r/app/inside"] {
            let own = run_work_lines(home.path(), folder, Ran::Now(41));
            assert!(own.contains("mine") && !own.contains("another"), "{own}");
            assert!(own.lines().next().unwrap().ends_with(" own"), "{own}");
        }
        pid_file(home.path(), 41, "cccc-3333");
        assert_eq!(
            run_work_lines(home.path(), "/r/app", Ran::Now(41)),
            "0 own\n",
            "nothing was typed in it yet"
        );
    }

    #[test]
    fn an_ended_session_is_read_from_the_transcript_it_wrote() {
        let home = tempfile::tempdir().unwrap();
        let dir = transcripts(home.path());
        for (name, at, changed, text) in [
            (
                "a",
                "2026-01-01T10:00:00.000Z",
                "202601011030",
                "the first session",
            ),
            (
                "b",
                "2026-01-01T12:00:00.000Z",
                "202601011230",
                "the second session",
            ),
            (
                "c",
                "2026-01-01T14:00:00.000Z",
                "202601011430",
                "the third session",
            ),
        ] {
            let file = dir.join(format!("{name}.jsonl"));
            let started = format!("{{\"type\":\"mode\"}}\n{}", typed(at, text));
            std::fs::write(&file, started).unwrap();
            last_changed(&file, changed);
        }
        for (end, part) in [
            ("2026-01-01T10:40:00.000Z", "the first session"),
            ("2026-01-01T12:40:00.000Z", "the second session"),
            ("2026-01-01T18:00:00.000Z", "the third session"),
        ] {
            let said = run_work_lines(home.path(), "/r/app", Ran::Until(end));
            assert!(said.contains(part), "ended {end}: {said}");
            assert_eq!(said.lines().count(), 2, "{said}");
        }
        let before = run_work_lines(
            home.path(),
            "/r/app",
            Ran::Until("2026-01-01T09:00:00.000Z"),
        );
        assert_eq!(before, "", "every transcript there is newer");
    }

    #[test]
    fn a_transcript_is_found_by_the_folder_it_ran_in() {
        let home = tempfile::tempdir().unwrap();
        let dir = home
            .path()
            .join(".claude/projects/-r-acme-com-app-wt-com-1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jsonl"), "other\nstep: review-1-ab12 one\n").unwrap();
        let script = transcript_lines_command("/r/acme.com/app_wt/com-1", "step: review-1-ab12");
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("HOME", home.path())
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "step: review-1-ab12 one\n"
        );
        assert!(out.status.success());

        // A step started again has two transcripts with its marker: the newest must come last.
        std::fs::write(dir.join("b.jsonl"), "step: review-1-ab12 two\n").unwrap();
        for (file, when) in [("a.jsonl", "202601010000"), ("b.jsonl", "202601020000")] {
            std::process::Command::new("touch")
                .args(["-t", when])
                .arg(dir.join(file))
                .status()
                .unwrap();
        }
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .env("HOME", home.path())
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "step: review-1-ab12 one\nstep: review-1-ab12 two\n"
        );

        let nothing = transcript_lines_command("/no/such/folder", "step: x");
        let out = std::process::Command::new("sh")
            .args(["-c", &nothing])
            .env("HOME", home.path())
            .output()
            .unwrap();
        assert!(out.status.success() && out.stdout.is_empty());
    }

    #[test]
    fn a_steps_transcripts_come_back_with_only_their_conversation() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app-wt-com-1");
        std::fs::create_dir_all(&dir).unwrap();
        let user = r#"{"type":"user","message":{"content":"go\nstep: fix-1-ab12"}}"#;
        let summary = r#"{"type":"summary","summary":"step: fix-1-ab12"}"#;
        let long = format!(
            r#"{{"type":"assistant","x":"{}"}}"#,
            "a".repeat(STEP_TRANSCRIPT_LINE_MAX)
        );
        std::fs::write(dir.join("a.jsonl"), format!("{user}\n{summary}\n{long}\n")).unwrap();
        std::fs::write(
            dir.join("b.jsonl"),
            "{\"type\":\"user\",\"message\":{\"content\":\"other\"}}\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(dir.join("a.jsonl"), dir.join("link.jsonl")).unwrap();
        let read = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            let script =
                step_transcript_command("/r/app_wt/com-1", &names, &["step: fix-1-ab12".into()]);
            let out = std::process::Command::new("sh")
                .args(["-c", &script])
                .env("HOME", home.path())
                .env_remove("CLAUDE_CONFIG_DIR")
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8_lossy(&out.stdout).to_string()
        };
        let want = format!("@@file a.jsonl\n{user}\n@@skipped\n");
        assert_eq!(read(&["a.jsonl"]), want);
        assert_eq!(
            read(&["b.jsonl"]),
            want,
            "a named file without the marker falls back to the folder"
        );
        assert_eq!(read(&[]), want, "the link to a.jsonl is not read");
        assert_eq!(read(&["link.jsonl", "gone.jsonl"]), want);
    }

    fn shell(script: &str) -> String {
        let out = std::process::Command::new("sh")
            .args(["-c", script])
            .output()
            .unwrap();
        assert!(out.status.success(), "{script}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=y", "-c", "user.email=y@y"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    // A repository and a linked worktree of it, with the worktree's result folder made.
    fn result_rig() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let top = tempfile::tempdir().unwrap();
        let main = top.path().join("main");
        std::fs::create_dir(&main).unwrap();
        git(&main, &["init", "-q"]);
        git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
        let tree = top.path().join("it's a tree");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                tree.to_str().unwrap(),
                "-b",
                "work",
            ],
        );
        let folder = std::path::PathBuf::from(git(
            &tree,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                RESULT_FOLDER,
            ],
        ));
        std::fs::create_dir_all(&folder).unwrap();
        (top, tree, folder)
    }

    #[test]
    fn a_result_file_is_read_from_the_worktrees_own_git_folder() {
        let (_top, tree, folder) = result_rig();
        let path = tree.to_str().unwrap();
        assert_eq!(shell(&result_file_command(path, "s-1-ab")), "");
        std::fs::write(folder.join("s-1-ab"), "the block").unwrap();
        assert_eq!(shell(&result_file_command(path, "s-1-ab")), "the block");
        assert_eq!(shell(&result_file_command(path, "s-2-ab")), "");
        assert!(
            folder.to_str().unwrap().contains("/.git/worktrees/"),
            "{folder:?}"
        );
        assert_eq!(git(&tree, &["status", "--porcelain"]), "");
        assert_eq!(shell(&result_file_command("/no/such/folder", "s-1-ab")), "");
    }

    #[test]
    fn a_result_file_is_refused_through_a_link_or_as_a_pipe() {
        let (top, tree, folder) = result_rig();
        let path = tree.to_str().unwrap();
        let secret = top.path().join("secret");
        std::fs::write(&secret, "a secret").unwrap();
        std::os::unix::fs::symlink(&secret, folder.join("s-1-ab")).unwrap();
        assert_eq!(shell(&result_file_command(path, "s-1-ab")), "");

        std::fs::remove_file(folder.join("s-1-ab")).unwrap();
        shell(&format!(
            "mkfifo {}",
            quote(folder.join("s-1-ab").to_str().unwrap())
        ));
        assert_eq!(shell(&result_file_command(path, "s-1-ab")), "");

        std::fs::remove_file(folder.join("s-1-ab")).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let elsewhere = top.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("s-1-ab"), "a secret").unwrap();
        std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
        assert_eq!(shell(&result_file_command(path, "s-1-ab")), "");
        let names = vec!["s-1-ab".to_string()];
        shell(&remove_result_files_command(path, &names));
        assert!(
            elsewhere.join("s-1-ab").exists(),
            "nothing followed the link"
        );
    }

    #[test]
    fn a_long_result_file_comes_back_one_byte_over_the_limit() {
        let (_top, tree, folder) = result_rig();
        std::fs::write(folder.join("s-1-ab"), "x".repeat(RESULT_FILE_MAX * 2)).unwrap();
        let read = shell(&result_file_command(tree.to_str().unwrap(), "s-1-ab"));
        assert_eq!(read.len(), RESULT_FILE_MAX + 1);
    }

    #[test]
    fn removing_result_files_touches_only_the_ones_named() {
        let (_top, tree, folder) = result_rig();
        let path = tree.to_str().unwrap();
        for file in ["s-1-ab", "s-2-ab", "s-1-other"] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        let names = vec!["s-1-ab".to_string(), "s-2-ab".to_string()];
        shell(&remove_result_files_command(path, &names));
        assert!(!folder.join("s-1-ab").exists() && !folder.join("s-2-ab").exists());
        assert!(folder.join("s-1-other").exists(), "another run's stays");

        shell(&remove_result_files_command(
            path,
            &["s-1-other".to_string()],
        ));
        assert!(!folder.exists(), "an empty folder goes");
        shell(&remove_result_files_command(path, &names));
        shell(&remove_result_files_command("/no/such/folder", &names));
    }

    fn run_token_lines(home: &std::path::Path, path: &str, markers: &[&str]) -> String {
        run_token_lines_for(home, path, markers, &[])
    }

    fn run_token_lines_for(
        home: &std::path::Path,
        path: &str,
        markers: &[&str],
        pids: &[u32],
    ) -> String {
        let markers: Vec<String> = markers.iter().map(|m| m.to_string()).collect();
        let out = std::process::Command::new("sh")
            .args(["-c", &token_lines_command(path, &markers, pids)])
            .env("HOME", home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    // Lines shaped like Claude Code's own: entry fields, then the message with its id before its
    // content, its usage with the totals before the nested details.
    fn reply(id: &str, input: u64, output: u64) -> String {
        format!(
            "{{\"parentUuid\":\"p\",\"isSidechain\":false,\"message\":{{\"model\":\"m\",\"id\":\"{id}\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[{{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"T\",\"input\":{{\"usage\":{{\"input_tokens\":999999}}}}}},{{\"type\":\"text\",\"text\":\"said \\\"input_tokens\\\":777 aloud\"}}],\"usage\":{{\"input_tokens\":{input},\"cache_creation_input_tokens\":100,\"cache_read_input_tokens\":1000,\"output_tokens\":{output},\"cache_creation\":{{\"ephemeral_5m_input_tokens\":100}},\"iterations\":[{{\"input_tokens\":55555,\"output_tokens\":66666}}]}}}},\"type\":\"assistant\",\"uuid\":\"u\"}}\n"
        )
    }

    #[test]
    fn a_transcript_is_counted_once_per_reply_and_says_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app");
        std::fs::create_dir_all(&dir).unwrap();
        let prompt = "{\"type\":\"user\",\"message\":{\"content\":\"secret words step: fix-1-ab12\"},\"toolUseResult\":{\"usage\":{\"input_tokens\":88888}}}\n";
        let mut main = prompt.to_string();
        main.push_str(&reply("msg_a", 10, 1));
        main.push_str(&reply("msg_a", 10, 5));
        main.push_str(&reply("msg_b", 20, 2));
        std::fs::write(dir.join("main.jsonl"), &main).unwrap();
        std::fs::write(dir.join("other.jsonl"), reply("msg_z", 500, 500)).unwrap();
        let said = run_token_lines(home.path(), "/r/app", &["fix-1-ab12", "fix-2-ab12"]);
        assert_eq!(
            crate::pipeline::tokens::parse_lines(&said).files,
            vec![(
                "main.jsonl".to_string(),
                crate::pipeline::tokens::Tokens {
                    input: 30,
                    cache_write: 200,
                    cache_read: 2000,
                    output: 7
                }
            )]
        );
        assert!(!said.contains("secret"), "{said}");
        assert_eq!(run_token_lines(home.path(), "/r/none", &["fix-1-ab12"]), "");
        assert_eq!(run_token_lines(home.path(), "/r/app", &["nothing-1-x"]), "");
    }

    #[test]
    fn a_session_shared_or_resumed_counts_each_reply_once_and_its_agents_too() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app");
        let agents = dir.join("two/subagents");
        std::fs::create_dir_all(&agents).unwrap();
        let mine = "{\"type\":\"user\",\"text\":\"step: fix-1-ab12 step: review-1-ab12\"}\n";
        let one = format!("{mine}{}", reply("msg_a", 10, 1));
        let two = format!("{mine}{}{}", reply("msg_a", 10, 1), reply("msg_b", 20, 2));
        std::fs::write(dir.join("one.jsonl"), one).unwrap();
        std::fs::write(dir.join("two.jsonl"), two).unwrap();
        std::fs::write(agents.join("agent-1.jsonl"), reply("msg_c", 40, 4)).unwrap();
        let said = run_token_lines(home.path(), "/r/app", &["fix-1-ab12", "review-1-ab12"]);
        let lines = crate::pipeline::tokens::parse_lines(&said).files;
        assert_eq!(lines.len(), 3, "{said}");
        let inputs: u64 = lines.iter().map(|(_, t)| t.input).sum();
        let outputs: u64 = lines.iter().map(|(_, t)| t.output).sum();
        assert_eq!((inputs, outputs), (70, 7));
        assert!(lines
            .iter()
            .any(|(f, _)| f == "two/subagents/agent-1.jsonl"));
    }

    #[test]
    fn a_transcript_with_no_reply_yet_is_found_with_nothing_used() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jsonl"), "{\"text\":\"fix-1-ab12\"}\n").unwrap();
        let said = run_token_lines(home.path(), "/r/app", &["fix-1-ab12"]);
        assert_eq!(said, "0 0 0 0 a.jsonl\n");
    }

    // Shaped like a real session file on this machine: one compact line, with hostSessionId and
    // other fields beside the id.
    fn pid_file(home: &std::path::Path, pid: u32, id: &str) {
        let dir = home.join(".claude/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{pid}.json")),
            format!("{{\"pid\":{pid},\"sessionId\":\"{id}\",\"cwd\":\"/r/app\",\"hostSessionId\":\"99999999\",\"name\":\"secret name\"}}"),
        )
        .unwrap();
    }

    #[test]
    fn a_live_session_on_a_transcript_with_no_marker_is_named_and_not_counted() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app");
        std::fs::create_dir_all(&dir).unwrap();
        let mine = format!(
            "{{\"text\":\"step: fix-1-ab12\"}}\n{}",
            reply("msg_a", 10, 1)
        );
        std::fs::write(dir.join("aaaa-1111.jsonl"), mine).unwrap();
        std::fs::write(
            dir.join("bbbb-2222.jsonl"),
            format!(
                "{{\"text\":\"secret words\"}}\n{}",
                reply("msg_b", 500, 500)
            ),
        )
        .unwrap();
        let markers = ["fix-1-ab12"];

        pid_file(home.path(), 41, "aaaa-1111");
        let said = run_token_lines_for(home.path(), "/r/app", &markers, &[41]);
        assert!(
            !said.contains("moved"),
            "still on its own transcript: {said}"
        );

        pid_file(home.path(), 41, "bbbb-2222");
        let said = run_token_lines_for(home.path(), "/r/app", &markers, &[41]);
        let read = crate::pipeline::tokens::parse_lines(&said);
        assert_eq!(read.moved, vec!["bbbb-2222.jsonl"], "{said}");
        assert_eq!(read.files.len(), 1, "{said}");
        assert_eq!(read.files[0].0, "aaaa-1111.jsonl");
        assert_eq!(
            read.files[0].1.input, 10,
            "the other transcript is not counted"
        );
        assert!(!said.contains("secret"), "{said}");
        for line in said.lines() {
            assert!(
                line.ends_with(".jsonl")
                    && line
                        .split(' ')
                        .rev()
                        .skip(1)
                        .all(|w| w == "moved" || w.parse::<u64>().is_ok()),
                "only numbers and file names: {line}"
            );
        }

        let quiet = run_token_lines_for(home.path(), "/r/app", &markers, &[]);
        assert!(!quiet.contains("moved"), "no live session to ask about");
        let gone = run_token_lines_for(home.path(), "/r/app", &markers, &[77]);
        assert!(!gone.contains("moved"), "no session file, nothing known");
        pid_file(home.path(), 41, "cccc-3333");
        let fresh = run_token_lines_for(home.path(), "/r/app", &markers, &[41]);
        assert!(
            !fresh.contains("moved"),
            "no transcript yet, so nothing used yet"
        );
    }

    #[test]
    fn a_session_file_that_is_not_an_id_sends_nothing_back() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/projects/-r-app");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jsonl"), "{\"text\":\"fix-1-ab12\"}\n").unwrap();
        pid_file(home.path(), 41, "../../secret; echo owned");
        let said = run_token_lines_for(home.path(), "/r/app", &["fix-1-ab12"], &[41]);
        assert_eq!(said, "0 0 0 0 a.jsonl\n");
    }

    #[test]
    fn a_tag_goes_on_the_ticket_or_the_folder() {
        assert_eq!(tagged("COM-1", "app", "ab12"), "COM-1-ab12");
        assert_eq!(tagged("-", "app", "ab12"), "app-ab12");
        assert_eq!(tagged("COM-1", "app", ""), "COM-1");
    }

    #[test]
    fn session_name_cases() {
        assert_eq!(session_name("mini", "-", "app3"), "mini-app3");
        assert_eq!(session_name("hp", "ENG-1301", "slot2"), "hp-eng-1301");
        assert_eq!(session_name("hp", "-", "other/x.y"), "hp-other-x-y");
    }

    #[tokio::test]
    async fn create_runs_tmux_new_with_quoted_folder() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with(""));
        let name = sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/my slots/slot2",
                    ticket: "ENG-1301",
                    folder_label: "slot2",
                    agent: &claude(),
                    start: Start::New,
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(name, "hp-eng-1301");
        let call = fake.calls().pop().unwrap();
        assert_eq!(call[0], "ssh");
        let script = start_script(
            &machine(false),
            "hp-eng-1301",
            "/r/my slots/slot2",
            "",
            "claude",
            &claude(),
        );
        assert_eq!(
            *call.last().unwrap(),
            format!(
                "{}{}",
                crate::ssh::REMOTE_PATH,
                crate::shell::login_shell(&script)
            )
        );
    }

    #[test]
    fn the_start_script_checks_the_agent_before_and_after_starting_it() {
        assert_eq!(
            start_script(
                &machine(false),
                "hp-app",
                "/r/my app",
                "",
                "claude --continue",
                &claude()
            ),
            format!(
                "command -v 'claude' >/dev/null 2>&1 || {{ echo 'Claude Code is not installed on hp' >&2; exit 127; }}; \
             n='hp-app'; i=2; \
             while tmux has-session -t \"=$n\" 2>/dev/null; do n='hp-app'-$i; i=$((i+1)); done; \
             rm -f \"$HOME/.cache/yardbell/turns/$n.json\"; \
             [ ! -d \"$HOME/.cache/yardbell/turns\" ] || find \"$HOME/.cache/yardbell/turns\" -type f -mtime +30 -exec rm -f '{{}}' + 2>/dev/null; \
             rm -f \"$HOME/.cache/yardbell/merges/$n\"; \
             tmux new -d -s \"$n\" -c '/r/my app' {} || exit $?; \
             sleep 1; \
             tmux has-session -t \"=$n\" 2>/dev/null || {{ echo 'Claude Code stopped as soon as it started on hp' >&2; exit 1; }}; \
             echo \"$n\"",
                quote(&signalled("claude --continue"))
            )
        );
    }

    #[tokio::test]
    async fn a_missing_agent_reports_that_it_is_not_installed() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "tmux new",
            Output::failed(127, "Claude Code is not installed on hp\n"),
        );
        let err = sessions(fake)
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::New,
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err, "Claude Code is not installed on hp");
    }

    fn task_id(fake: &FakeRunner) -> String {
        let calls = fake.calls().concat().join(" ");
        let at = calls.find("/task-").expect("a task file") + 1;
        calls[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect()
    }

    #[test]
    fn the_new_sessions_shell_reads_the_task_and_removes_its_file() {
        assert_eq!(
            read_task("task-ab12cd34"),
            r#""$(cat "$HOME/.cache/yardbell/tasks/task-ab12cd34" && rm -f "$HOME/.cache/yardbell/tasks/task-ab12cd34")""#
        );
    }

    #[tokio::test]
    async fn a_task_is_passed_to_the_agent_when_it_starts() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with(""));
        fake.stub("yardbell/tasks", Output::ok_with(""));
        sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::Task("fix login"),
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(fake.inputs(), vec![Some("fix login".to_string()), None]);
        let script = start_script(
            &machine(false),
            "hp-app",
            "/r/app",
            "",
            &format!("claude {}", read_task(&task_id(&fake))),
            &claude(),
        );
        assert_eq!(
            last_command(&fake),
            format!(
                "{}{}",
                crate::ssh::REMOTE_PATH,
                crate::shell::login_shell(&script)
            )
        );
    }

    #[tokio::test]
    async fn a_long_task_never_goes_on_the_tmux_command_line() {
        let task = "Fix the login redirect and say how you proved it. ".repeat(400);
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with(""));
        fake.stub("yardbell/tasks", Output::ok_with(""));
        sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::Task(&task),
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(fake.inputs()[0].as_deref(), Some(task.as_str()));
        let start = last_command(&fake);
        assert!(!start.contains("Fix the login redirect"), "{start}");
        assert!(start.len() < 4000, "{} characters", start.len());
    }

    const MCP_CONFIG: &str = r#"{"mcpServers":{"linear":{"type":"http","url":"https://mcp.linear.app/mcp","headers":{"Authorization":"Bearer lin_api_secret"}}}}"#;

    fn task_with_mcp(agent: &Agent) -> Launch<'_> {
        Launch {
            folder_path: "/r/app",
            ticket: "-",
            folder_label: "app",
            agent,
            start: Start::Task("fix login"),
            mcp_config: Some(MCP_CONFIG),
            read_only: false,
            fence: None,
        }
    }

    #[tokio::test]
    async fn the_mcp_config_goes_on_stdin_and_only_its_path_after_the_task() {
        for local in [true, false] {
            let fake = Arc::new(FakeRunner::default());
            fake.stub("tmux new", Output::ok_with(""));
            fake.stub("yardbell/tasks", Output::ok_with(""));
            fake.stub(
                "yardbell/mcp",
                Output::ok_with("/home/u/.cache/yardbell/mcp/mcp-1.json\n"),
            );
            sessions(fake.clone())
                .create(&machine(local), task_with_mcp(&claude()))
                .await
                .unwrap();
            for call in fake.calls() {
                assert!(!call.join(" ").contains("lin_api_secret"), "{call:?}");
            }
            assert_eq!(
                fake.inputs(),
                vec![
                    Some(MCP_CONFIG.to_string()),
                    Some("fix login".to_string()),
                    None
                ]
            );
            let script = start_script(
                &machine(local),
                "hp-app",
                "/r/app",
                "",
                &format!(
                    "claude {} --mcp-config '/home/u/.cache/yardbell/mcp/mcp-1.json'",
                    read_task(&task_id(&fake))
                ),
                &claude(),
            );
            assert!(last_command(&fake).ends_with(&crate::shell::login_shell(&script)));
        }
    }

    const FENCE: &str = "/home/u/.cache/yardbell/bin-1";

    fn task_behind_the_fence(agent: &Agent, protect_main: bool) -> Launch<'_> {
        Launch {
            folder_path: "/r/app",
            ticket: "-",
            folder_label: "app",
            agent,
            start: Start::Task("fix login"),
            mcp_config: None,
            read_only: false,
            fence: Some(Fence { protect_main }),
        }
    }

    #[tokio::test]
    async fn a_session_starts_behind_the_block() {
        for protect_main in [false, true] {
            let fake = Arc::new(FakeRunner::default());
            fake.stub("tmux new", Output::ok_with(""));
            fake.stub("yardbell/tasks", Output::ok_with(""));
            fake.stub(".yardbell-fence", Output::ok_with(&format!("{FENCE}\n")));
            sessions(fake.clone())
                .create(
                    &machine(false),
                    task_behind_the_fence(&claude(), protect_main),
                )
                .await
                .unwrap();
            assert_eq!(
                fake.inputs(),
                vec![
                    Some(crate::fence::SCRIPT.to_string()),
                    Some("fix login".to_string()),
                    None
                ]
            );
            let env = format!("{} ", crate::fence::prefix(FENCE, protect_main));
            let script = start_script(
                &machine(false),
                "hp-app",
                "/r/app",
                &env,
                &format!("claude {}", read_task(&task_id(&fake))),
                &claude(),
            );
            assert!(last_command(&fake).ends_with(&crate::shell::login_shell(&script)));
            assert!(
                last_command(&fake).contains(r"command -v '\''claude'\''"),
                "the fence is not taken for the agent: {}",
                last_command(&fake)
            );
        }
    }

    #[tokio::test]
    async fn a_session_does_not_start_when_the_block_cannot_be_written() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            ".yardbell-fence",
            Output::failed(
                1,
                "mkdir: cannot create directory: No space left on device\n",
            ),
        );
        let err = sessions(fake.clone())
            .create(&machine(false), task_behind_the_fence(&claude(), false))
            .await
            .unwrap_err();
        assert_eq!(
            err,
            "cannot put the merge fence on hp, so the session did not start: mkdir: cannot create directory: No space left on device"
        );
        assert_eq!(fake.calls().len(), 1);
    }

    #[test]
    fn no_block_when_agents_may_merge() {
        let mut pulls = crate::config::PullRequests::default();
        assert_eq!(
            Fence::for_folder(&pulls, "app", "/r/app", false),
            Some(Fence {
                protect_main: false
            })
        );
        pulls.agents_merge = true;
        pulls.protect_main = vec!["**".into()];
        assert_eq!(Fence::for_folder(&pulls, "app", "/r/app", false), None);
    }

    #[test]
    fn the_fence_stays_on_ai_work_when_agents_may_merge() {
        let pulls = crate::config::PullRequests {
            agents_merge: true,
            ..Default::default()
        };
        assert_eq!(
            Fence::for_folder(&pulls, "web", "/r/web", true),
            Some(Fence { protect_main: true })
        );
        assert_eq!(Fence::for_folder(&pulls, "web", "/r/web", false), None);
    }

    #[test]
    fn ai_work_never_pushes_to_main() {
        let pulls = crate::config::PullRequests::default();
        assert!(pulls.protect_main.is_empty());
        let protects = |ai| {
            Fence::for_folder(&pulls, "web", "/r/web", ai)
                .unwrap()
                .protect_main
        };
        assert!(protects(true));
        assert!(!protects(false));
    }

    #[test]
    fn main_is_protected_only_in_the_folders_named() {
        let pulls = crate::config::PullRequests {
            protect_main: vec!["commslayer/*".into(), "/srv/shop".into()],
            ..Default::default()
        };
        let protects = |label: &str, path: &str| {
            Fence::for_folder(&pulls, label, path, false)
                .unwrap()
                .protect_main
        };
        assert!(protects("commslayer/app", "/r/commslayer/app"));
        assert!(protects(
            "commslayer/slots/slot2",
            "/r/commslayer/slots/slot2"
        ));
        assert!(protects("shop", "/srv/shop"));
        assert!(!protects("mahalli/accounts", "/r/mahalli/accounts"));
        assert!(!protects("commslayer", "/r/commslayer"));
    }

    #[tokio::test]
    async fn a_session_does_not_start_when_its_mcp_config_cannot_be_written() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "yardbell/mcp",
            Output::failed(1, "mkdir: cannot create directory: Permission denied\n"),
        );
        let err = sessions(fake.clone())
            .create(&machine(false), task_with_mcp(&claude()))
            .await
            .unwrap_err();
        assert_eq!(
            err,
            "cannot write the MCP config on hp: mkdir: cannot create directory: Permission denied"
        );
        assert_eq!(fake.calls().len(), 1);
    }

    #[tokio::test]
    async fn a_session_does_not_start_when_its_task_cannot_be_written() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "yardbell/tasks",
            Output::failed(1, "No space left on device\n"),
        );
        let err = sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::Task("fix login"),
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err, "cannot write the task on hp: No space left on device");
        assert_eq!(fake.calls().len(), 1, "no session was started");
    }

    #[test]
    fn the_task_file_is_readable_only_by_the_account() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".cache/yardbell/tasks");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let stale = dir.join("task-old00000");
        std::fs::File::create(&stale)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600))
            .unwrap();
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("umask 000; {}", task_script("task-new11111")))
            .env("HOME", home.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"fix login").unwrap();
        assert!(child.wait().unwrap().success());
        let file = dir.join("task-new11111");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fix login");
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&dir), 0o700);
        assert!(!stale.exists(), "a task left behind days ago is removed");
    }

    #[test]
    fn a_long_task_reaches_the_agent_of_a_real_session_whole() {
        use std::io::Write;
        if std::process::Command::new("tmux")
            .arg("-V")
            .output()
            .is_err()
        {
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let sock = home.path().join("tmux.sock");
        let got = home.path().join("got.txt");
        let task = "Say 'why', quote \"this\", keep $HOME and `date` as they are;\n"
            .repeat(400)
            .trim_end()
            .to_string();
        let shell = |script: &str, input: &str| {
            let mut child = std::process::Command::new("bash")
                .arg("-c")
                .arg(script)
                .env("HOME", home.path())
                .env_remove("TMUX")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            child.wait_with_output().unwrap()
        };
        assert!(shell(&task_script("task-long2222"), &task).status.success());
        let writes = format!(
            "printf %s \"$1\" > {}; sleep 5",
            quote(&got.display().to_string())
        );
        let agent = Agent {
            command: format!("sh -c {} agent", quote(&writes)),
            prompt_arg: Some(String::new()),
            acp: None,
            ..claude()
        };
        let run = agent.with_task(&read_task("task-long2222")).unwrap();
        let script = start_script(
            &machine(true),
            "yb-long-task",
            &home.path().display().to_string(),
            "",
            &run,
            &agent,
        )
        .replace(
            "tmux ",
            &format!(
                "tmux -S {} -f /dev/null ",
                quote(&sock.display().to_string())
            ),
        );
        let started = shell(&script, "");
        let whole = || std::fs::metadata(&got).is_ok_and(|m| m.len() == task.len() as u64);
        let mut waited = 0;
        while !whole() && waited < 50 {
            std::thread::sleep(Duration::from_millis(100));
            waited += 1;
        }
        let _ = std::process::Command::new("tmux")
            .arg("-S")
            .arg(&sock)
            .arg("kill-server")
            .env_remove("TMUX")
            .output();
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
        assert_eq!(std::fs::read_to_string(&got).unwrap(), task);
        assert!(!home
            .path()
            .join(".cache/yardbell/tasks/task-long2222")
            .exists());
    }

    #[test]
    fn the_mcp_config_file_is_readable_only_by_the_account() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let cache = tempfile::tempdir().unwrap();
        let dir = cache.path().join("yardbell/mcp");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let stale = dir.join("mcp-0000000000000000.json");
        std::fs::File::create(&stale)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(40 * 24 * 3600))
            .unwrap();
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("umask 000; {}", mcp_config_script(MCP_CONFIG)))
            .env("XDG_CACHE_HOME", cache.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(MCP_CONFIG.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let file = std::path::PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
        assert_eq!(file.parent().unwrap(), dir);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), MCP_CONFIG);
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&dir), 0o700);
        assert!(!stale.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn read_captures_the_pane_and_send_types_then_presses_enter() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("capture-pane", Output::ok_with("line 1\nline 2\n"));
        fake.stub("send-keys", Output::ok_with(""));
        let s = sessions(fake.clone());
        let text = s.read(&machine(false), "hp-app", 50).await.unwrap();
        assert_eq!(text, "line 1\nline 2\n");
        assert!(last_command(&fake).contains("tmux capture-pane -p -J -t '=hp-app:' -S -50"));
        s.send(&machine(false), "hp-app", "yes, it's fine")
            .await
            .unwrap();
        assert!(last_command(&fake).ends_with(&send_script("hp-app")));
        assert_eq!(
            fake.inputs().last().unwrap().as_deref(),
            Some("yes, it's fine")
        );
    }

    #[tokio::test]
    async fn text_holds_nothing_a_terminal_takes_as_keys() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("load-buffer", Output::ok_with(""));
        let s = sessions(fake.clone());
        let text = "line\tone\r\nred \x1b[31mtwo\x1b[201~\r!rm\x07\u{9b}3~ é ✓\n";
        s.send(&machine(false), "hp-app", text).await.unwrap();
        s.paste(&machine(false), "hp-app", text, false)
            .await
            .unwrap();
        let clean = "line\tone\nred [31mtwo[201~\n!rm3~ é ✓\n";
        for input in fake.inputs() {
            assert_eq!(input.as_deref(), Some(clean));
        }
    }

    #[tokio::test]
    async fn pasted_text_presses_enter_only_when_asked() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("load-buffer", Output::ok_with(""));
        let s = sessions(fake.clone());
        s.paste(&machine(false), "hp-app", "a note\nsecond", false)
            .await
            .unwrap();
        let held = last_command(&fake);
        assert!(held.ends_with(&paste_script("hp-app", false)), "{held}");
        assert!(!held.contains("Enter"), "{held}");
        s.paste(&machine(false), "hp-app", "go", true)
            .await
            .unwrap();
        assert!(last_command(&fake).ends_with(&send_script("hp-app")));
        assert_eq!(
            fake.inputs(),
            vec![Some("a note\nsecond".to_string()), Some("go".to_string())]
        );
    }

    #[tokio::test]
    async fn sent_text_goes_on_stdin_and_never_on_a_command_line() {
        let text = "deploy with token lin_api_SENT and\nsecond line";
        for local in [true, false] {
            let fake = Arc::new(FakeRunner::default());
            fake.stub("load-buffer", Output::ok_with(""));
            sessions(fake.clone())
                .send(&machine(local), "hp-app", text)
                .await
                .unwrap();
            let calls = fake.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0][0], if local { "bash" } else { "ssh" });
            for call in &calls {
                assert!(!call.join(" ").contains("lin_api_SENT"), "{call:?}");
                assert!(!call.join(" ").contains("second line"), "{call:?}");
            }
            assert_eq!(fake.inputs(), vec![Some(text.to_string())]);
        }
    }

    #[tokio::test]
    async fn a_failed_send_reports_tmux_s_error() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "load-buffer",
            Output::failed(1, "can't find session: =hp-app\n"),
        );
        let err = sessions(fake)
            .send(&machine(false), "hp-app", "hello")
            .await
            .unwrap_err();
        assert_eq!(err, "can't find session: =hp-app");
    }

    // Runs the script against a private tmux server, as the dev harness and CI can.
    #[test]
    fn send_script_types_the_text_into_a_real_pane() {
        if std::process::Command::new("tmux")
            .arg("-V")
            .output()
            .is_err()
        {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("tmux.sock");
        let out = dir.path().join("got.txt");
        let tmux = |args: &[&str]| {
            std::process::Command::new("tmux")
                .arg("-S")
                .arg(&sock)
                .args(args)
                .env_remove("TMUX")
                .output()
                .unwrap()
        };
        let reader = format!(
            "IFS= read -r line; printf '%s' \"$line\" > {}",
            quote(&out.display().to_string())
        );
        assert!(tmux(&[
            "-f",
            "/dev/null",
            "new",
            "-d",
            "-s",
            "hp-app",
            "-x",
            "80",
            "-y",
            "20",
            "sh",
            "-c",
            &reader
        ])
        .status
        .success());
        let script = send_script("hp-app").replace(
            "tmux ",
            &format!("tmux -S {} ", quote(&sock.display().to_string())),
        );
        let mut child = std::process::Command::new("bash")
            .arg("-c")
            .arg(&script)
            .stdin(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(b"it's $HOME `x`")
            .unwrap();
        let done = child.wait_with_output().unwrap();
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let mut got = String::new();
        for _ in 0..50 {
            got = std::fs::read_to_string(&out).unwrap_or_default();
            if !got.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        tmux(&["kill-server"]);
        assert_eq!(got, "it's $HOME `x`");
        let buffers = String::from_utf8_lossy(&tmux(&["list-buffers"]).stdout).into_owned();
        assert!(!buffers.contains("yardbell-send"), "{buffers}");
    }

    #[tokio::test]
    async fn stop_pid_ends_an_agent_suspended_with_ctrl_z() {
        // Started through a shell that exits at once, like an agent in its own terminal, so the
        // test process is not its parent and it does not linger as a zombie.
        let out = std::process::Command::new("bash")
            .args(["-c", "sleep 300 >/dev/null 2>&1 & echo $!"])
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
        let stopped = std::process::Command::new("kill")
            .args(["-STOP", &pid.to_string()])
            .status()
            .unwrap();
        assert!(stopped.success());
        let real = Sessions::new(
            Arc::new(crate::shell::RealRunner::default()),
            Ssh::new(tempfile::tempdir().unwrap().keep()),
        );
        let started = std::time::Instant::now();
        real.stop_pid(&machine(true), pid).await.unwrap();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    fn claude() -> Agent {
        crate::agents::builtin().remove(0)
    }

    fn signalled(run: &str) -> String {
        format!("{run} {}", turns::flag(&claude()).unwrap())
    }

    #[tokio::test]
    async fn a_sessions_last_turn_is_read_from_its_machine() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "yardbell/turns\"/'hp-app.json'",
            Output::ok_with("{\"hook_event_name\":\"Stop\",\"last_assistant_message\":\"Done.\"}"),
        );
        let s = sessions(fake.clone());
        let turn = s.turn(&machine(false), "hp-app").await.unwrap();
        assert_eq!((turn.text.as_str(), turn.paused()), ("Done.", false));
        assert_eq!(s.turn(&machine(false), "hp-other").await, None);
    }

    fn last_command(fake: &FakeRunner) -> String {
        fake.calls().pop().unwrap().last().unwrap().clone()
    }

    #[tokio::test]
    async fn a_read_only_start_turns_off_editing_for_claude_and_codex_only() {
        let builtin = crate::agents::builtin();
        let by = |n: &str| builtin.iter().find(|a| a.name == n).unwrap().clone();
        let started = |agent: Agent, start: Start<'static>, read_only: bool, mcp: bool| async move {
            let fake = Arc::new(FakeRunner::default());
            fake.stub("tmux new", Output::ok_with(""));
            fake.stub("yardbell/tasks", Output::ok_with(""));
            fake.stub("yardbell/mcp", Output::ok_with("/c/mcp-1.json\n"));
            sessions(fake.clone())
                .create(
                    &machine(true),
                    Launch {
                        folder_path: "/r/app",
                        ticket: "-",
                        folder_label: "app",
                        agent: &agent,
                        start,
                        mcp_config: mcp.then_some(MCP_CONFIG),
                        read_only,
                        fence: None,
                    },
                )
                .await
                .unwrap();
            let task = matches!(start, Start::Task(_)).then(|| read_task(&task_id(&fake)));
            (last_command(&fake), task.unwrap_or_default())
        };
        let ran = |agent: &str, run: &str| {
            crate::shell::login_shell(&start_script(
                &machine(true),
                "hp-app",
                "/r/app",
                "",
                run,
                &by(agent),
            ))
        };
        let task = Start::Task("review it");
        for (agent, start, read_only, mcp, run) in [
            ("claude", task, true, true, "claude TASK --disallowed-tools 'Edit,Write,NotebookEdit' --mcp-config '/c/mcp-1.json'"),
            ("codex", task, true, false, "codex TASK --sandbox read-only"),
            ("claude", Start::Resume, true, false, "claude --continue --disallowed-tools 'Edit,Write,NotebookEdit'"),
            ("codex", Start::Resume, true, false, "codex resume --last --sandbox read-only"),
            ("claude", task, false, true, "claude TASK --mcp-config '/c/mcp-1.json'"),
            ("codex", task, false, false, "codex TASK"),
            ("gemini", task, true, false, "gemini -i TASK"),
        ] {
            let (cmd, task) = started(by(agent), start, read_only, mcp).await;
            let run = run.replace("TASK", &task);
            assert!(cmd.ends_with(&ran(agent, &run)), "{run}: {cmd}");
        }
    }

    #[tokio::test]
    async fn resume_uses_the_agents_resume_command() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with(""));
        sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::Resume,
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap();
        assert!(last_command(&fake).contains(r"'\''claude --continue --settings "));
    }

    #[tokio::test]
    async fn starts_the_chosen_agent() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with(""));
        let codex = crate::agents::builtin()
            .into_iter()
            .find(|a| a.name == "codex")
            .unwrap();
        let s = sessions(fake.clone());
        s.create(
            &machine(false),
            Launch {
                folder_path: "/r/app",
                ticket: "-",
                folder_label: "app",
                agent: &codex,
                start: Start::New,
                mcp_config: None,
                read_only: false,
                fence: None,
            },
        )
        .await
        .unwrap();
        assert!(last_command(&fake).contains(r"printf %s '\''codex'\''; grep "));
        s.create(
            &machine(false),
            Launch {
                folder_path: "/r/app",
                ticket: "-",
                folder_label: "app",
                agent: &codex,
                start: Start::Resume,
                mcp_config: None,
                read_only: false,
                fence: None,
            },
        )
        .await
        .unwrap();
        assert!(last_command(&fake).contains(r"printf %s '\''codex resume --last'\''; grep "));
    }

    #[tokio::test]
    async fn open_shell_reuses_or_starts_a_plain_tmux_session_in_the_root() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux", Output::ok_with(""));
        let mut m = machine(false);
        m.root = "~/code".into();
        let name = sessions(fake.clone()).open_shell(&m).await.unwrap();
        assert_eq!(name, "hp-shell");
        let cmd = last_command(&fake);
        assert!(cmd.contains(r#"p='~/code'; case "$p" in"#), "{cmd}");
        assert!(
            cmd.ends_with(r#"tmux has-session -t '=hp-shell' 2>/dev/null || tmux new -d -s 'hp-shell' -c "$p""#),
            "{cmd}"
        );
    }

    #[tokio::test]
    async fn stop_pid_waits_for_the_process_to_exit() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("kill ", Output::ok_with(""));
        sessions(fake.clone())
            .stop_pid(&machine(false), 4242)
            .await
            .unwrap();
        let cmd = last_command(&fake);
        assert!(cmd.contains("kill 4242"), "{cmd}");
        assert!(cmd.contains("kill -0 4242"), "{cmd}");
        assert!(cmd.contains("still running"), "{cmd}");
    }

    #[tokio::test]
    async fn create_takes_the_next_free_name_when_the_folder_has_a_session() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with("motd line\nhp-app-2\n"));
        let name = sessions(fake.clone())
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::New,
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(name, "hp-app-2");
        let cmd = last_command(&fake);
        assert!(cmd.contains("while tmux has-session"), "{cmd}");
    }

    #[tokio::test]
    async fn create_failure_returns_stderr() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::failed(1, "duplicate session: hp-app"));
        let err = sessions(fake)
            .create(
                &machine(false),
                Launch {
                    folder_path: "/r/app",
                    ticket: "-",
                    folder_label: "app",
                    agent: &claude(),
                    start: Start::New,
                    mcp_config: None,
                    read_only: false,
                    fence: None,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err, "duplicate session: hp-app");
    }

    #[tokio::test]
    async fn starting_or_stopping_a_session_sets_aside_what_was_typed_under_its_name() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("tmux new", Output::ok_with("hp-app\n"));
        fake.stub("kill-session", Output::ok_with(""));
        let s = sessions(fake);
        let notes = |s: &Sessions| {
            s.drafts
                .sent("hp", "hp-app", Some(9), text_keys("notes", false), false)
        };
        let enter = |s: &Sessions| s.drafts.sent("hp", "hp-app", Some(9), [Key::Enter], false);
        notes(&s);
        assert!(enter(&s), "notes then Enter is a message");
        notes(&s);
        s.stop(&machine(false), "hp-app").await.unwrap();
        assert!(!enter(&s), "after a stop");
        notes(&s);
        let launch = Launch {
            folder_path: "/r/app",
            ticket: "-",
            folder_label: "app",
            agent: &claude(),
            start: Start::New,
            mcp_config: None,
            read_only: false,
            fence: None,
        };
        s.create(&machine(false), launch).await.unwrap();
        assert!(!enter(&s), "after a start under the same name");
    }

    #[tokio::test]
    async fn a_stop_that_fails_keeps_what_was_typed() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub(
            "kill-session",
            Output::failed(255, "ssh: connect to host hp: timed out"),
        );
        let s = sessions(fake);
        s.drafts
            .sent("hp", "hp-app", Some(9), text_keys("notes", false), false);
        assert!(s.stop(&machine(false), "hp-app").await.is_err());
        assert!(s.drafts.sent("hp", "hp-app", Some(9), [Key::Enter], false));
    }

    #[tokio::test]
    async fn stop_kills_session() {
        let fake = Arc::new(FakeRunner::default());
        fake.stub("kill-session", Output::ok_with(""));
        sessions(fake.clone())
            .stop(&machine(false), "hp-app")
            .await
            .unwrap();
        assert_eq!(
            fake.calls().pop().unwrap().last().unwrap(),
            r#"PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:/snap/bin:$HOME/.local/bin"; export PATH; tmux kill-session -t '=hp-app'"#
        );
    }

    #[test]
    fn scroll_sends_wheels_to_mouse_programs_and_copy_mode_otherwise() {
        let up = scroll_command("hp-app", -3);
        assert!(
            up.contains("'#{alternate_on}#{mouse_any_flag}#{mouse_sgr_flag} #{pane_height}'"),
            "{up}"
        );
        assert!(up.contains("while [ $i -lt 3 ]"), "{up}");
        assert!(up.contains(r"\033[<64;1;%sM"), "{up}");
        assert!(
            up.ends_with(r"else tmux copy-mode -e -t '=hp-app:' \; send-keys -X -t '=hp-app:' -N 3 scroll-up; fi"),
            "{up}"
        );
        let down = scroll_command("hp-app", 5);
        assert!(down.contains(r"\033[<65;1;%sM"), "{down}");
        assert!(
            down.ends_with("else tmux send-keys -X -t '=hp-app:' -N 5 scroll-down; fi"),
            "{down}"
        );
        assert!(scroll_command("hp-app", -900).contains("while [ $i -lt 200 ]"));
    }

    #[test]
    fn installed_script_checks_each_agent_program() {
        let script = installed_script(&[claude()]);
        assert_eq!(
            script,
            "command -v 'claude' >/dev/null 2>&1 && echo 'agent claude'; true"
        );
    }

    #[test]
    fn size_command_frees_the_owner_and_ignores_the_rest() {
        let plan = Plan {
            owner: Some("aa".into()),
            ignored: vec!["bb".into()],
        };
        let cmd = size_command("hp-app", &plan);
        let owner = cmd.find("@yb_aa").unwrap();
        let other = cmd.find("@yb_bb").unwrap();
        assert!(owner < other, "{cmd}");
        assert!(cmd.contains("tmux show -qv -t '=hp-app:' @yb_aa"), "{cmd}");
        assert!(cmd.contains("-f '!ignore-size'; c=$("), "{cmd}");
        assert!(cmd.ends_with("-f 'ignore-size'; true"), "{cmd}");
        assert_eq!(size_command("hp-app", &Plan::default()), "true");
    }

    #[test]
    fn a_viewer_records_its_client_pid_before_attaching() {
        let s = sessions(Arc::new(FakeRunner::default()));
        let local = s.viewer_argv(&machine(true), "hp-app", "ab12");
        assert_eq!(local[..2], ["bash", "-c"]);
        assert!(
            local[2].starts_with(r#"tmux set -q -t '=hp-app:' @yb_ab12 "$$"; exec tmux -u -T clipboard attach -t '=hp-app:'"#),
            "{}",
            local[2]
        );
        let remote = s.viewer_argv(&machine(false), "hp-app", "ab12");
        assert_eq!(remote[1], "-t");
        assert!(remote.last().unwrap().contains("@yb_ab12"));
    }

    #[test]
    fn attach_argv_remote_and_local() {
        let s = sessions(Arc::new(FakeRunner::default()));
        let remote = s.attach_argv(&machine(false), "hp-app");
        assert_eq!(remote[0], "ssh");
        assert_eq!(remote[1], "-t");
        assert_eq!(
            remote.last().unwrap(),
            r#"PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:/snap/bin:$HOME/.local/bin"; export PATH; tmux -u -T clipboard attach -t '=hp-app' \; set-option -w window-size latest"#
        );
        assert_eq!(
            s.attach_argv(&machine(true), "hp-app"),
            vec![
                "tmux",
                "-u",
                "-T",
                "clipboard",
                "attach",
                "-t",
                "=hp-app",
                ";",
                "set-option",
                "-w",
                "window-size",
                "latest"
            ]
        );
    }

    #[test]
    fn host_terminal_escapes_quotes() {
        let argv: Vec<String> = vec![
            "ssh".into(),
            "-t".into(),
            "hp".into(),
            "tmux attach -t 'a\"b'".into(),
        ];
        let script = applescript(HostTerminal::Iterm2, &argv).unwrap();
        assert_eq!(
            script,
            r#"tell application "iTerm2" to create window with default profile command "'ssh' '-t' 'hp' 'tmux attach -t '\\''a\"b'\\'''""#
        );
        let term = applescript(HostTerminal::Terminal, &argv).unwrap();
        assert!(term.starts_with(r#"tell application "Terminal" to do script ""#));
        assert!(applescript(HostTerminal::None, &argv).is_none());
    }

    #[tokio::test]
    async fn host_terminal_none_errors() {
        let s = sessions(Arc::new(FakeRunner::default()));
        let err = s
            .open_on_host(HostTerminal::None, &["true".into()])
            .await
            .unwrap_err();
        assert_eq!(err, "not available on this host");
    }
}
