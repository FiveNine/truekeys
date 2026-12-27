// Bump all channel names together if the shared frame format changes.
macro_rules! version {
    () => {
        "v4"
    };
}

pub const WINDOWS_KEY: &str = concat!("live-win-", version!());
pub const LINUX_KEY: &str = concat!("live-", version!());
