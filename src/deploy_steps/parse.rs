use crate::followups;

pub(crate) const HEADS: [&str; 2] = ["deploy steps", "deploy step"];
pub const ASK: &str = "At the end of your last message, list under \"Deploy steps:\" every step production needs for your change that the code does not do by itself, also those you listed before, one line each starting \"- before:\" or \"- after:\" the deploy: a command to run once, a job to enqueue by hand, an ENV value or secret to add or remove (by name, never the value), a flag to turn on or remove, an admin setting to change, or an infrastructure change that must ship first. Write \"Deploy steps: none\" when there are none.";
pub const LINE: &str = "before: or after: the deploy, then a step production needs that the code does not do (an ENV key or secret by name, never its value); one per line, also those listed before, or none";

// None without such a list, which says nothing about what the agent listed before.
pub fn taken(text: &str) -> Option<(Vec<String>, String)> {
    followups::listed(text, &HEADS, &followups::HEADS)
}

pub fn without(text: &str) -> String {
    taken(text).map_or_else(|| text.to_string(), |(_, rest)| rest)
}

pub fn asked(prompt: &str, on: bool) -> String {
    match on && !prompt.trim().is_empty() {
        true => format!("{prompt}\n\n{ASK}"),
        false => prompt.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "before: add PAYMENTS_WEBHOOK_SECRET to production";
    const B: &str = "after: run `bin/rails orders:backfill` once";
    const UP: &str = "the README names the old port";

    #[test]
    fn both_lists_are_read_in_either_order_with_or_without_a_blank_line() {
        let steps = format!("Deploy steps:\n- {A}\n- {B}");
        let ups = format!("Follow-ups:\n- {UP}");
        for gap in ["\n", "\n\n"] {
            for (first, second) in [(&steps, &ups), (&ups, &steps)] {
                let text = format!("Done.\n\n{first}{gap}{second}");
                let (items, rest) = taken(&text).unwrap_or_else(|| panic!("nothing in {text}"));
                assert_eq!(items, vec![A, B], "{text}");
                assert_eq!(
                    followups::taken(&rest),
                    Some((vec![UP.to_string()], "Done.".to_string())),
                    "{text}"
                );
                assert_eq!(followups::taken(&text).unwrap().0, vec![UP], "{text}");
            }
        }
    }

    #[test]
    fn none_is_an_empty_list_and_silence_is_no_list() {
        assert_eq!(
            taken("Pushed.\n\nDeploy steps: none"),
            Some((vec![], "Pushed.".to_string()))
        );
        assert_eq!(taken(&asked("Fix the login.", true)), None);
        assert_eq!(asked("Fix the login.", false), "Fix the login.");
        assert_eq!(asked(" ", true), " ");
    }
}
