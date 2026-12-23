use serde::{Deserialize, Serialize};

pub mod fenced;
pub mod line;
pub mod place;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiWork {
    pub key: String,
    pub title: String,
}
