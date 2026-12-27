//! A plugin's Linux parent-death signal is tied to the thread that forked
//! it. A short-lived UI/RPC worker must not become the parent of a cached
//! plugin. Keep one sleeping spawner per process, created only on first use.
use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::{OnceLock, mpsc};

struct Request {
    cmd: Command,
    reply: mpsc::SyncSender<io::Result<Child>>,
}

fn launch(mut cmd: Command) -> io::Result<Child> {
    unsafe {
        cmd.pre_exec(|| {
            unsafe extern "C" {
                fn setpgid(pid: i32, pgid: i32) -> i32;
                fn prctl(option: i32, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> i32;
            }
            const PR_SET_PDEATHSIG: i32 = 1;
            const SIGKILL: usize = 9;
            if setpgid(0, 0) != 0 || prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.spawn()
}

fn start() -> io::Result<mpsc::SyncSender<Request>> {
    let (tx, rx) = mpsc::sync_channel::<Request>(4);
    std::thread::Builder::new().name("tomoyo-plugin-spawn".into()).stack_size(512 * 1024).spawn(move || {
        for req in rx {
            if let Err(mpsc::SendError(Ok(mut child))) = req.reply.send(launch(req.cmd)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    })?;
    Ok(tx)
}

pub(super) fn spawn(cmd: Command) -> io::Result<Child> {
    static OWNER: OnceLock<io::Result<mpsc::SyncSender<Request>>> = OnceLock::new();
    let owner = OWNER.get_or_init(start).as_ref().map_err(|e| io::Error::new(e.kind(), e.to_string()))?;
    let closed = || io::Error::new(io::ErrorKind::BrokenPipe, "plugin spawner unavailable");
    let (reply, rx) = mpsc::sync_channel(1);
    owner.send(Request { cmd, reply }).map_err(|_| closed())?;
    rx.recv().map_err(|_| closed())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::Stdio;

    #[test]
    fn plugin_survives_rpc_worker_exit() {
        let mut child = std::thread::spawn(|| {
            let mut cmd = Command::new("cat");
            cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
            spawn(cmd).unwrap()
        }).join().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let sent = pipe.write_all(b"second RPC after worker exit");
        drop(pipe);
        let out = child.wait_with_output().unwrap();
        assert!(sent.is_ok() && out.status.success());
        assert_eq!(out.stdout, b"second RPC after worker exit");
    }
}
