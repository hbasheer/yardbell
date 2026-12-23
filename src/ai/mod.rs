use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub mod fenced;
pub mod line;
pub mod place;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiWork {
    pub key: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Ask {
    pub about: String,
    pub question: String,
    #[serde(default)]
    pub found: String,
    #[serde(default)]
    pub advice: String,
    #[serde(default)]
    pub why: String,
    pub choices: Vec<Choice>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
}

fn sized(what: &str, text: &str, least: usize, most: usize) -> Result<(), String> {
    let count = text.trim().chars().count();
    if count < least || text.chars().count() > most {
        return Err(match least {
            0 => format!("Not asked: {what} is at most {most} characters"),
            _ => format!("Not asked: {what} is {least} to {most} characters"),
        });
    }
    Ok(())
}

impl Ask {
    pub fn check(&self) -> Result<(), String> {
        sized("about", &self.about, 1, 80)?;
        sized("question", &self.question, 1, 300)?;
        sized("found", &self.found, 0, 600)?;
        sized("advice", &self.advice, 0, 600)?;
        sized("why", &self.why, 0, 600)?;
        if !(1..=4).contains(&self.choices.len()) {
            return Err("Not asked: give 1 to 4 choices".into());
        }
        let mut keys = HashSet::new();
        for choice in &self.choices {
            sized("a choice's key", &choice.key, 1, 40)?;
            sized("a choice's label", &choice.label, 1, 60)?;
            if !keys.insert(choice.key.as_str()) {
                return Err(format!(
                    "Not asked: two choices have the key {}",
                    choice.key
                ));
            }
        }
        Ok(())
    }
}
