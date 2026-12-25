/// Error from a reader or writer. Unsupported *features* never error; they go in the [`Report`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not a readable document of the format.
    Parse {
        /// The format that failed to parse.
        format: &'static str,
        /// What was wrong.
        message: String,
    },
    /// The document has no composition.
    Empty,
    /// The document could not be written.
    Other(String),
}

/// `Result` with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;


impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse {format, message} => write!(f, "{format} parse error: {message}"),
            Self::Empty => f.write_str("the document contains no timeline"),
            Self::Other(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for Error {}
