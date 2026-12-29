use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

// A PDF of the largest size an agent may be sent fits in one line when the agent repeats it.
pub(super) const LONGEST_LINE: usize = if cfg!(test) { 1 } else { 64 } * 1024 * 1024;
const COMPLAINT_KEPT: usize = 64 * 1024;

#[derive(Debug, PartialEq)]
pub(super) struct TooLong;

pub(super) fn too_long(label: &str) -> String {
    format!(
        "{label} was stopped because it printed a line of more than {} MB, which Dispatch does not read",
        LONGEST_LINE / (1024 * 1024)
    )
}

// The lines an agent prints. One that is not valid text is left out, and nothing read so far is
// lost when a wait for the next line is given up.
pub(super) struct Output<R> {
    from: BufReader<R>,
    line: Vec<u8>,
    longest: usize,
}

impl<R: AsyncRead + Unpin> Output<R> {
    pub(super) fn new(from: R) -> Output<R> {
        Output::up_to(from, LONGEST_LINE)
    }

    pub(super) fn up_to(from: R, longest: usize) -> Output<R> {
        Output {
            from: BufReader::new(from),
            line: Vec::new(),
            longest,
        }
    }

    pub(super) async fn next(&mut self) -> Result<Option<String>, TooLong> {
        loop {
            let read = self.from.fill_buf().await.unwrap_or_default();
            let over = read.is_empty();
            if over && self.line.is_empty() {
                return Ok(None);
            }
            let end = read.iter().position(|b| *b == b'\n');
            let piece = &read[..end.unwrap_or(read.len())];
            if self.line.len() + piece.len() > self.longest {
                self.line = Vec::new();
                return Err(TooLong);
            }
            self.line.extend_from_slice(piece);
            let used = piece.len() + usize::from(end.is_some());
            self.from.consume(used);
            if end.is_none() && !over {
                continue;
            }
            let mut line = std::mem::take(&mut self.line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if let Ok(line) = String::from_utf8(line) {
                return Ok(Some(line));
            }
        }
    }
}

// The end of what an agent prints as errors, which can say why it failed.
pub(super) struct Complaint {
    text: Arc<Mutex<String>>,
    flooded: Arc<Notify>,
    reading: JoinHandle<()>,
}

impl Complaint {
    pub(super) fn of<R: AsyncRead + Unpin + Send + 'static>(from: R) -> Complaint {
        let text = Arc::new(Mutex::new(String::new()));
        let flooded = Arc::new(Notify::new());
        let (heard, flood) = (text.clone(), flooded.clone());
        let reading = tokio::spawn(async move {
            let mut lines = Output::new(from);
            loop {
                match lines.next().await {
                    Ok(Some(line)) => keep(&mut heard.lock().expect("agent stderr lock"), &line),
                    Ok(None) => return,
                    Err(TooLong) => return flood.notify_one(),
                }
            }
        });
        Complaint {
            text,
            flooded,
            reading,
        }
    }

    pub(super) async fn flooded(&self) {
        self.flooded.notified().await;
    }

    // Something the agent left behind can hold its error output open, so the end is not waited
    // for longer than this.
    pub(super) async fn all(&mut self) -> String {
        let _ = tokio::time::timeout(crate::shell::Duration::from_secs(2), &mut self.reading).await;
        self.text.lock().expect("agent stderr lock").clone()
    }
}

fn keep(text: &mut String, line: &str) {
    text.push_str(line);
    text.push('\n');
    if text.len() > COMPLAINT_KEPT {
        let mut cut = text.len() - COMPLAINT_KEPT;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text.drain(..cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_line_that_is_not_text_is_left_out_and_a_long_one_ends_the_reading() {
        let said = b"one\r\n\xff\xfe\ntwo\n\nlast";
        let mut lines = Output::up_to(&said[..], 5);
        for wanted in ["one", "two", "", "last"] {
            assert_eq!(lines.next().await, Ok(Some(wanted.to_string())));
        }
        assert_eq!(lines.next().await, Ok(None));
        let mut lines = Output::up_to(&b"fits\nthis does not"[..], 5);
        assert_eq!(lines.next().await, Ok(Some("fits".to_string())));
        assert_eq!(lines.next().await, Err(TooLong));
    }

    #[test]
    fn only_the_end_of_the_errors_is_kept() {
        let mut text = String::new();
        for _ in 0..30_000 {
            keep(&mut text, "مشكلة");
        }
        keep(&mut text, "the last one");
        assert!(text.len() <= COMPLAINT_KEPT && text.ends_with("the last one\n"));
    }
}
