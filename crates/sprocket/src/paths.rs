use std::path::PathBuf;

pub(crate) fn sprocket_home() -> PathBuf {
    if let Some(home) = std::env::var_os("SPROCKET_HOME") {
        return PathBuf::from(home);
    }
    dirs::home_dir().map_or_else(|| PathBuf::from(".sprocket"), |home| home.join(".sprocket"))
}
