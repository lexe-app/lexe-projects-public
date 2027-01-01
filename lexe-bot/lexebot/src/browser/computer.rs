//! A home's computer, as the browser's driver reaches it ([`Machine`]).

use std::{
    borrow::Cow,
    ops::{Deref, Range},
    path::Path,
    sync::Arc,
};

use async_trait::async_trait;
use lexe_bot_agent::computer::{self, Computer, ComputerError};
#[cfg(test)]
use lexe_bot_agent::test_utils::{self, MemoryComputer};
#[cfg(test)]
use lexe_bot_core::session::ComputerState;
#[cfg(test)]
use lexe_cloud_browser::fake::FakeBrowser;
use lexe_cloud_browser::machine::{
    Connection, Exec, ExecOutput, ExitStatus, FileRead, Machine, MachineError,
};

use super::private::Scratch;

/// A computer, `C`, as the driver's machine.
pub(super) struct AsMachine<C> {
    pub computer: C,
    /// Where a private browser keeps its files, in place of the home
    /// directory.
    pub scratch: Option<Arc<Scratch>>,
}

impl<C> AsMachine<C> {
    /// `computer`, for a browser of the home directory's.
    pub(super) fn new(computer: C) -> Self {
        let scratch = None;
        Self { computer, scratch }
    }

    /// The driver's `path`, as the computer takes it.
    fn path<'p>(&self, path: &'p Path) -> Cow<'p, Path> {
        match &self.scratch {
            Some(scratch) => scratch.folder.join(path).into(),
            None => path.into(),
        }
    }
}

#[async_trait]
impl<C, T> Machine for AsMachine<C>
where
    C: Deref<Target = T> + Send + Sync,
    T: Computer + ?Sized,
{
    async fn ready(&self) -> Result<(), MachineError> {
        self.computer.ready().await.map_err(machine_error)
    }

    async fn exec(&self, exec: Exec) -> Result<ExecOutput, MachineError> {
        let mut exec = computer::Exec {
            argv: exec.argv,
            cwd: None,
            env: exec.env,
            stdin: exec.stdin,
            timeout: exec.timeout,
            private: false,
        };
        if let Some(scratch) = &self.scratch {
            scratch.confine(&mut exec);
        }
        let running = self.computer.exec(exec).await.map_err(machine_error)?;
        let (stdout, stderr, status) = running.output().await;
        let status = status.map(|status| match status {
            computer::ExitStatus::Code(code) => ExitStatus::Code(code),
            computer::ExitStatus::Killed => ExitStatus::Killed,
        });
        Ok(ExecOutput {
            stdout,
            stderr,
            status,
        })
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, MachineError> {
        let read = self
            .computer
            .read(&self.path(path), range)
            .await
            .map_err(machine_error)?;
        Ok(FileRead {
            data: read.data,
            size: read.size,
        })
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), MachineError> {
        self.computer
            .write(&self.path(path), data)
            .await
            .map_err(machine_error)
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<(), MachineError> {
        let (from, to) = (self.path(from), self.path(to));
        let renamed = self.computer.rename(&from, &to, true).await;
        renamed.map_err(machine_error)
    }

    async fn connect(&self, port: u16) -> Result<Connection, MachineError> {
        let connection =
            self.computer.connect(port).await.map_err(machine_error)?;
        Ok(Box::new(connection))
    }
}

/// The driver's machine's `error`, as the computer's.
pub(super) fn computer_error(error: MachineError) -> ComputerError {
    match error {
        MachineError::Unavailable => ComputerError::Unavailable,
        MachineError::NotFound(path) => ComputerError::NotFound(path),
        MachineError::PermissionDenied(path) =>
            ComputerError::PermissionDenied(path),
        MachineError::Exists(path) => ComputerError::Exists(path),
        MachineError::NotEmpty(path) => ComputerError::NotEmpty(path),
        MachineError::Other(why) => ComputerError::Other(why),
    }
}

/// The computer's `error`, as the driver's machine's.
fn machine_error(error: ComputerError) -> MachineError {
    match error {
        ComputerError::Unavailable => MachineError::Unavailable,
        ComputerError::NotFound(path) => MachineError::NotFound(path),
        ComputerError::PermissionDenied(path) =>
            MachineError::PermissionDenied(path),
        ComputerError::Exists(path) => MachineError::Exists(path),
        ComputerError::NotEmpty(path) => MachineError::NotEmpty(path),
        // As text, which keeps the agent's advice to call request_folder.
        error @ (ComputerError::Unshared(_) | ComputerError::ReadOnly(_)) =>
            MachineError::Other(error.to_string()),
        ComputerError::Other(why) => MachineError::Other(why),
    }
}

/// A fake browser on a ready computer, which runs it, as
/// [`FakeBrowser::on_machine`] does for the driver alone.
#[cfg(test)]
pub(crate) fn fake_browser() -> (FakeBrowser, Arc<MemoryComputer>) {
    let browser = FakeBrowser::default();
    let computer = Arc::new(MemoryComputer::new(ComputerState::Ready));
    let starting = browser.clone();
    computer.on_exec(move |exec| {
        let exec = Exec {
            argv: exec.argv.clone(),
            env: exec.env.clone(),
            stdin: exec.stdin.clone(),
            timeout: exec.timeout,
        };
        let output = starting.exec(&exec);
        let status = match output.status.expect("The fake's commands exit") {
            ExitStatus::Code(code) => computer::ExitStatus::Code(code),
            ExitStatus::Killed => computer::ExitStatus::Killed,
        };
        test_utils::ExecOutput {
            stdout: output.stdout,
            stderr: output.stderr,
            status,
        }
    });
    let connecting = browser.clone();
    computer.on_connect(move |port| {
        let stream = connecting.connect(port).map_err(computer_error)?;
        Ok(Box::new(stream) as computer::Connection)
    });
    (browser, computer)
}
