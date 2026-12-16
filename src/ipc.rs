use interprocess::local_socket::{prelude::*, GenericFilePath, ListenerOptions};
use std::io;
use std::path::Path;

pub type IpcStream = LocalSocketStream;
pub type IpcListener = LocalSocketListener;

#[cfg(unix)]
const MPV_SOCKET_UNIX: &str = "/tmp/mpv-launcher.sock";
#[cfg(unix)]
const CONTROL_SOCKET_UNIX: &str = "/tmp/mpv-playlist-manager-ctl.sock";
#[cfg(windows)]
const MPV_PIPE_WINDOWS: &str = r"\\.\pipe\mpv-launcher";
#[cfg(windows)]
const CONTROL_PIPE_WINDOWS: &str = r"\\.\pipe\mpv-playlist-manager-ctl";

pub fn mpv_endpoint() -> &'static str {
    #[cfg(unix)]
    {
        MPV_SOCKET_UNIX
    }
    #[cfg(windows)]
    {
        MPV_PIPE_WINDOWS
    }
}

pub fn connect_mpv() -> io::Result<IpcStream> {
    connect(mpv_endpoint())
}

pub fn connect_control() -> io::Result<IpcStream> {
    #[cfg(unix)]
    let endpoint = CONTROL_SOCKET_UNIX;
    #[cfg(windows)]
    let endpoint = CONTROL_PIPE_WINDOWS;
    connect(endpoint)
}

pub fn bind_control_listener() -> io::Result<IpcListener> {
    #[cfg(unix)]
    let endpoint = CONTROL_SOCKET_UNIX;
    #[cfg(windows)]
    let endpoint = CONTROL_PIPE_WINDOWS;

    let name = Path::new(endpoint).to_fs_name::<GenericFilePath>()?;
    ListenerOptions::new()
        .name(name)
        .try_overwrite(true)
        .create_sync()
}

pub fn remove_mpv_endpoint() -> io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::remove_file(MPV_SOCKET_UNIX)
    }
    #[cfg(windows)]
    {
        Ok(())
    }
}

pub fn remove_control_endpoint() -> io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::remove_file(CONTROL_SOCKET_UNIX)
    }
    #[cfg(windows)]
    {
        Ok(())
    }
}

fn connect(endpoint: &str) -> io::Result<IpcStream> {
    let name = Path::new(endpoint).to_fs_name::<GenericFilePath>()?;
    LocalSocketStream::connect(name)
}
