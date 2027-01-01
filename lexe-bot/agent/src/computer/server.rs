//! The tool server, which `lexebot computer` runs inside the computer, as the
//! agent's user, for [`RemoteComputer`]s to act through.
//!
//! It asks for no credentials: whoever can reach its address can act as the
//! agent, so it must listen only where `lexebot` alone can reach it.
//!
//! [`RemoteComputer`]: crate::computer::remote::RemoteComputer

use std::{future::Future, io, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    time::{self, Instant},
};

use crate::computer::{
    Computer, Connection, Exec,
    protocol::{self, Call, Env, Reply},
};

/// Serves `computer` on `listener`, one call per connection, until
/// accepting fails.
pub async fn serve(
    listener: TcpListener,
    computer: Arc<dyn Computer>,
) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let computer = computer.clone();
        // A failed call fails its own connection alone.
        tokio::spawn(async move { answer(stream, &*computer).await });
    }
}

/// Reads one call from `stream`, and answers it.
async fn answer(
    mut stream: TcpStream,
    computer: &dyn Computer,
) -> io::Result<()> {
    // A client that sends no call in time is dropped.
    let call = time::timeout(protocol::PATIENCE, protocol::recv(&mut stream));
    let Ok(call) = call.await else {
        return Ok(());
    };
    let Some(call) = call? else {
        return Ok(());
    };
    let reply = match call {
        Call::Ping => beating(&mut stream, computer.ready())
            .await?
            .map(|()| Reply::Ok),
        Call::Exec {
            argv,
            cwd,
            env: Env(env),
            stdin,
            timeout_ms,
        } => {
            let exec = Exec {
                argv,
                cwd,
                env,
                stdin,
                timeout: timeout_ms.map(Duration::from_millis),
                // The client wraps a private command in one that makes it so.
                private: false,
            };
            return exec_call(stream, computer, exec).await;
        }
        Call::Read { path, range } => {
            let range = range.map(|(start, end)| start..end);
            let read = computer.read(&path, range);
            beating(&mut stream, read).await?.map(|read| Reply::Data {
                data: read.data,
                size: Some(read.size),
            })
        }
        Call::Stat { path } => beating(&mut stream, computer.stat(&path))
            .await?
            .map(Reply::from),
        Call::Write { path, data } =>
            beating(&mut stream, computer.write(&path, &data))
                .await?
                .map(|()| Reply::Ok),
        Call::Append {
            path,
            data,
            private,
        } => beating(&mut stream, computer.append(&path, &data, private))
            .await?
            .map(|()| Reply::Ok),
        Call::List { path } => beating(&mut stream, computer.list(&path))
            .await?
            .map(Reply::entries),
        Call::CreateDir { path } =>
            beating(&mut stream, computer.create_dir(&path))
                .await?
                .map(|()| Reply::Ok),
        Call::Rename {
            from,
            to,
            replace: _,
            keep_mode: true,
        } => beating(&mut stream, computer.replace(&from, &to))
            .await?
            .map(|()| Reply::Ok),
        Call::Rename {
            from,
            to,
            replace,
            keep_mode: false,
        } => beating(&mut stream, computer.rename(&from, &to, replace))
            .await?
            .map(|()| Reply::Ok),
        Call::Remove { path, recursive } =>
            beating(&mut stream, computer.remove(&path, recursive))
                .await?
                .map(|()| Reply::Ok),
        Call::Disk => beating(&mut stream, computer.disk())
            .await?
            .map(Reply::from),
        Call::Connect { port } =>
            return connect_call(stream, computer, port).await,
    };
    let reply = reply.unwrap_or_else(|error| Reply::Error {
        error: error.into(),
    });
    protocol::send(&mut stream, &reply).await
}

/// Runs `exec`, and sends its events as it makes them, until it exits or
/// the client hangs up, which kills it.
async fn exec_call(
    mut stream: TcpStream,
    computer: &dyn Computer,
    exec: Exec,
) -> io::Result<()> {
    let mut events = match computer.exec(exec).await {
        Ok(events) => events,
        Err(error) => {
            let reply = Reply::Error {
                error: error.into(),
            };
            return protocol::send(&mut stream, &reply).await;
        }
    };
    protocol::send(&mut stream, &Reply::Ok).await?;

    let (mut reader, mut writer) = stream.split();
    let mut buf = [0; 1];
    let mut heartbeat = heartbeats();
    loop {
        tokio::select! {
            _ = heartbeat.tick() =>
                protocol::send(&mut writer, &Reply::Heartbeat).await?,
            event = events.next() => {
                let Some(event) = event else {
                    return Ok(());
                };
                let reply = Reply::from(event);
                protocol::send(&mut writer, &reply).await?;
                if matches!(reply, Reply::Exit { .. }) {
                    return Ok(());
                }
            }
            // The client sends nothing more, so a read ends only when it
            // hangs up.
            _ = reader.read(&mut buf) => return Ok(()),
        }
    }
}

/// Connects to `port` on the computer, then carries bytes between it and
/// the client.
async fn connect_call(
    mut stream: TcpStream,
    computer: &dyn Computer,
    port: u16,
) -> io::Result<()> {
    let connection = match beating(&mut stream, computer.connect(port)).await? {
        Ok(connection) => connection,
        Err(error) => {
            let reply = Reply::Error {
                error: error.into(),
            };
            return protocol::send(&mut stream, &reply).await;
        }
    };
    protocol::send(&mut stream, &Reply::Ok).await?;
    carry(stream, connection).await
}

/// Carries bytes both ways between `client` and `port` until both have
/// closed, or neither sends for [`protocol::IDLE`]. An end that closes
/// closes the other's writing half.
async fn carry(client: TcpStream, port: Connection) -> io::Result<()> {
    let (moved, mut moves) = watch::channel(());
    let (mut client_read, mut client_write) = tokio::io::split(client);
    let (mut port_read, mut port_write) = tokio::io::split(port);
    let up = pump(&mut client_read, &mut port_write, &moved);
    let down = pump(&mut port_read, &mut client_write, &moved);
    let idle = async {
        let idle = protocol::IDLE;
        while let Ok(Ok(())) = time::timeout(idle, moves.changed()).await {}
    };
    tokio::select! {
        carried = async { tokio::try_join!(up, down) } => carried.map(drop),
        () = idle => Ok(()),
    }
}

/// Copies `from` to `to`, telling `moved` of each piece, until `from` ends,
/// then closes `to`.
async fn pump(
    from: &mut (impl AsyncRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    moved: &watch::Sender<()>,
) -> io::Result<()> {
    let mut buf = vec![0; 16 << 10];
    loop {
        let read = from.read(&mut buf).await?;
        if read == 0 {
            return to.shutdown().await;
        }
        moved.send_replace(());
        to.write_all(&buf[..read]).await?;
        to.flush().await?;
    }
}

/// `future`'s output, with a heartbeat sent on `stream` while it runs.
async fn beating<T>(
    stream: &mut TcpStream,
    future: impl Future<Output = T>,
) -> io::Result<T> {
    tokio::pin!(future);
    let mut heartbeat = heartbeats();
    loop {
        tokio::select! {
            output = &mut future => return Ok(output),
            _ = heartbeat.tick() =>
                protocol::send(stream, &Reply::Heartbeat).await?,
        }
    }
}

/// Ticks every [`protocol::HEARTBEAT`], from one from now.
fn heartbeats() -> time::Interval {
    let heartbeat = protocol::HEARTBEAT;
    time::interval_at(Instant::now() + heartbeat, heartbeat)
}
