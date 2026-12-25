use interprocess::local_socket::{prelude::*, ListenerOptions, Name};
use std::io;

#[cfg(unix)]
use interprocess::local_socket::GenericFilePath;
#[cfg(windows)]
use interprocess::local_socket::GenericNamespaced;
#[cfg(unix)]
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

fn control_endpoint() -> &'static str {
    #[cfg(unix)]
    {
        CONTROL_SOCKET_UNIX
    }
    #[cfg(windows)]
    {
        CONTROL_PIPE_WINDOWS
    }
}

fn to_socket_name(endpoint: &str) -> io::Result<Name<'_>> {
    #[cfg(unix)]
    {
        Path::new(endpoint).to_fs_name::<GenericFilePath>()
    }
    #[cfg(windows)]
    {
        let pipe_name = endpoint.strip_prefix(r"\\.\pipe\").unwrap_or(endpoint);
        pipe_name.to_ns_name::<GenericNamespaced>()
    }
}

pub fn connect_mpv() -> io::Result<IpcStream> {
    connect(mpv_endpoint())
}

#[cfg(windows)]
pub fn connect_control_once() -> io::Result<IpcStream> {
    connect(control_endpoint())
}

pub fn connect_control() -> io::Result<IpcStream> {
    #[cfg(unix)]
    {
        connect(control_endpoint())
    }
    #[cfg(windows)]
    {
        let mut last_err = None;
        for _ in 0..250 {
            match connect(control_endpoint()) {
                Ok(stream) => return Ok(stream),
                Err(err) => {
                    if err.raw_os_error() == Some(231)
                        || err.kind() == io::ErrorKind::NotFound
                        || err.kind() == io::ErrorKind::WouldBlock
                    {
                        last_err = Some(err);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        continue;
                    }
                    return Err(err);
                }
            }
        }
        Err(last_err
            .unwrap_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Control pipe busy")))
    }
}

pub fn bind_control_listener() -> io::Result<IpcListener> {
    let name = to_socket_name(control_endpoint())?;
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
    let name = to_socket_name(endpoint)?;
    LocalSocketStream::connect(name)
}
