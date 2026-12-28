/// Why a desktop service could not do what was asked. The text is for logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn new(message: impl ToString) -> Self {
        Self(message.to_string())
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::new(error)
    }
}
#[cfg(target_os = "linux")]
impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self::new(error)
    }
}
#[cfg(windows)]
impl From<windows::core::Error> for Error {
    fn from(error: windows::core::Error) -> Self {
        Self::new(error)
    }
}
