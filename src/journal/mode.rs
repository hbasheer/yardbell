use super::{Entry, Who};

pub fn taken(machine: &str, session: &str, by_typing: bool) -> Entry {
    let text = match by_typing {
        true => format!("Took over {session} by typing in it"),
        false => format!("Took over {session}"),
    };
    Entry::by(Who::You, "mode.taken", text).session(machine, session)
}

pub fn handed(machine: &str, session: &str, line: &str) -> Entry {
    let text = match line {
        "" => format!("Handed {session} to the AI"),
        line => format!("Handed {session} to the AI: {line}"),
    };
    Entry::by(Who::You, "mode.handed", text).session(machine, session)
}

pub fn paused() -> Entry {
    Entry::by(Who::You, "mode.paused", "Paused the AI")
}

pub fn resumed() -> Entry {
    Entry::by(Who::You, "mode.resumed", "Resumed the AI")
}
