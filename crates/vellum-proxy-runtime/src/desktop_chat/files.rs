//! Fetches files the signed-in account attached, which no other account can
//! open.

use async_trait::async_trait;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    pub bytes: Vec<u8>,
    /// From the response, if it named one. Not trusted for images.
    pub media_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    TooLarge,
    /// Gone, refused or unreachable. The text is for the log and names no file.
    Unavailable(String),
}

#[async_trait]
pub trait FileSource: Send + Sync {
    async fn fetch(&self, file_id: &str) -> Result<FileContent, FileError>;
}

/// Downloads through ChatGPT's file endpoint with the login of the request
/// being answered.
pub struct ChatGptFiles {
    _client: reqwest::Client,
    _backend: String,
    _login: reqwest::header::HeaderMap,
}

impl ChatGptFiles {
    /// `login` holds the headers of Desktop's own request that identify it.
    pub fn new(
        client: reqwest::Client,
        backend: impl Into<String>,
        login: reqwest::header::HeaderMap,
    ) -> Self {
        Self {
            _client: client,
            _backend: backend.into(),
            _login: login,
        }
    }
}

#[async_trait]
impl FileSource for ChatGptFiles {
    async fn fetch(&self, _file_id: &str) -> Result<FileContent, FileError> {
        Err(FileError::Unavailable("not implemented".into()))
    }
}
