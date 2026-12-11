//! A port-forward (`lexe-cloud browser port-forward`): the browser in a
//! desktop reaches servers on the caller's loopback, at the same ports,
//! through the desktop's browser stream.
//!
//! The CLI sends a [`Step::PortForward`], and the browser service listens on
//! each port on the desktop's loopback ([`Listeners`]). Once the service has
//! answered `ok`, the connection carries HTTP/2: the service is its client
//! ([`carry`]), the CLI its server ([`serve`]). Each connection the service
//! accepts is a stream of its own, `POST /<port>`, whose bodies are the
//! connection's bytes, both ways. The CLI dials that port on its own
//! loopback and answers 200, or 502 if nothing listens there, which closes
//! the connection. A stream names a port and no address: the CLI dials
//! nothing else, and a stream for a port it doesn't forward ends the forward.
//!
//! HTTP/2's windows bound what a forward holds, whatever its connections'
//! readers do: a part of a stream's window is released only once its bytes
//! are written on, so a reader that stalls holds its stream's window and no
//! more, and the other streams go on.

use std::{
    collections::BTreeSet,
    future::poll_fn,
    io,
    net::{Ipv4Addr, Ipv6Addr},
    task::{Context, Poll},
    time::Duration,
};

use anyhow::{Context as _, bail};
use bytes::Bytes;
use futures_util::stream::{FuturesUnordered, StreamExt};
use h2::{Reason, RecvStream, SendStream, client::SendRequest};
use http::{Method, StatusCode};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

use crate::browser::{
    self, DEFAULT_SESSION, ErrorKind, PROTOCOL_VERSION, Reply, Request, Step,
    StepError, text,
};

#[cfg(test)]
mod test;

/// The most connections a forward carries at once, each on a stream of its
/// own. The next waits, unaccepted, in its listener's backlog.
pub const MAX_CONNECTIONS: usize = 32;
/// HTTP/2's window for one connection, each way.
pub const STREAM_WINDOW: u32 = 256 << 10;
/// HTTP/2's window for a whole forward, each way.
pub const CONNECTION_WINDOW: u32 = 2 << 20;
/// The most bytes of a stream's headers.
pub const MAX_HEADERS: u32 = 4 << 10;
/// The most bytes a pump reads from a connection before it sends them on:
/// one HTTP/2 frame's.
const MAX_READ: usize = 16 << 10;
/// How long the CLI tries to reach a port on its loopback.
const DIAL_TIMEOUT: Duration = Duration::from_secs(5);
/// What the CLI's server lets the service open at once.
const MAX_STREAMS: u32 = MAX_CONNECTIONS as u32;

/// A forward's listeners: on each of its ports, on `127.0.0.1`, and on `::1`
/// where the machine has it.
pub struct Listeners(Vec<(u16, TcpListener)>);

impl Listeners {
    /// Listens on each of `ports`, which [`browser::check_ports`] passed: on
    /// all of them, or, refused, on none.
    pub async fn bind(ports: &[u16]) -> Result<Self, StepError> {
        let mut listeners = Vec::with_capacity(2 * ports.len());
        for &port in ports {
            let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
            listeners.push((port, v4.map_err(|e| unbound(port, e))?));
            // A machine without IPv6's loopback listens on IPv4's alone.
            match TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
                Ok(v6) => listeners.push((port, v6)),
                Err(e) if e.kind() == io::ErrorKind::AddrInUse =>
                    return Err(unbound(port, e)),
                Err(_) => (),
            }
        }
        Ok(Self(listeners))
    }

    /// The next connection any of them has, and its port.
    fn poll_accept(
        &self,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<(TcpStream, u16)>> {
        for (port, listener) in &self.0 {
            if let Poll::Ready(accepted) = listener.poll_accept(cx) {
                return Poll::Ready(
                    accepted.map(|(socket, _)| (socket, *port)),
                );
            }
        }
        Poll::Pending
    }
}

/// The service's end of a forward, over `stream` once it has answered `ok`:
/// HTTP/2's client, carrying each connection `listeners` accept on a stream
/// of its own, until the HTTP/2 connection ends. The listeners and every
/// connection close with it. An error if HTTP/2 failed, or accepting did.
pub async fn carry(
    listeners: Listeners,
    stream: impl AsyncRead + AsyncWrite + Unpin,
) -> anyhow::Result<()> {
    let (requests, connection) = client()
        .handshake::<_, Bytes>(stream)
        .await
        .context("Failed to start HTTP/2")?;
    tokio::select! {
        ended = connection => ended.context("HTTP/2 failed"),
        failed = accept_all(&listeners, requests) =>
            Err(failed).context("Failed to accept a connection"),
    }
}

/// Accepts each connection on `listeners` once it holds one of
/// [`MAX_CONNECTIONS`] permits, and carries it on a stream `requests` opens,
/// until accepting fails: why.
async fn accept_all(
    listeners: &Listeners,
    requests: SendRequest<Bytes>,
) -> io::Error {
    let permits = Semaphore::new(MAX_CONNECTIONS);
    let mut carried = FuturesUnordered::new();
    loop {
        // The permit first, so that a connection past them waits in the
        // backlog.
        let accepted = async {
            let permit = permits.acquire().await.expect("Never closed");
            let accepted = poll_fn(|cx| listeners.poll_accept(cx)).await;
            accepted.map(|(socket, port)| (socket, port, permit))
        };
        tokio::select! {
            accepted = accepted => {
                let (socket, port, permit) = match accepted {
                    Ok(accepted) => accepted,
                    Err(e) => return e,
                };
                let requests = requests.clone();
                carried.push(async move {
                    carry_one(requests, socket, port).await;
                    drop(permit);
                });
            }
            Some(()) = carried.next() => (),
        }
    }
}

/// Carries `socket`, accepted on `port`, on a stream `requests` opens,
/// `POST /<port>`, once the CLI answers 200; else closes it.
async fn carry_one(requests: SendRequest<Bytes>, socket: TcpStream, port: u16) {
    let _ = socket.set_nodelay(true);
    // HTTP/2 needs a scheme, and a URI with one has a host: neither means
    // anything here.
    let request = http::Request::post(format!("http://localhost/{port}"))
        .body(())
        .expect("A valid request");
    let opened = async {
        let mut requests = requests.ready().await?;
        let (response, send) = requests.send_request(request, false)?;
        Ok::<_, h2::Error>((response.await?, send))
    };
    match opened.await {
        Ok((response, send)) if response.status() == StatusCode::OK =>
            pump(socket, send, response.into_body()).await,
        // Nothing listens on the port there, or the forward is ending.
        _ => (),
    }
}

/// Asks the browser service on `stream` to forward `ports`, in place of a
/// step: an error, worded for the CLI, unless it answered `ok`.
pub async fn start(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    ports: &[u16],
) -> anyhow::Result<()> {
    let request = Request {
        v: PROTOCOL_VERSION,
        session: DEFAULT_SESSION.to_owned(),
        step: Step::PortForward {
            ports: ports.to_vec(),
        },
    };
    let reply = browser::call(stream, &request)
        .await
        .context("Failed to reach the browser service")?
        .context("The browser service closed without an answer")?;
    match reply {
        Reply::Ok(_) => Ok(()),
        Reply::Error(e) if e.kind == ErrorKind::UnknownStep =>
            bail!("Your desktop's release has no port-forward yet"),
        Reply::Error(e) => bail!("{}", text::error(&e)),
    }
}

/// The CLI's end of a forward of `ports`, over `stream` once the service has
/// answered `ok`: HTTP/2's server, dialing each stream's port on this
/// machine's loopback. Says when nothing listens on a port, once until a
/// dial to it succeeds. Ends when the stream does: an error if the desktop
/// broke HTTP/2, or opened a stream that isn't a `POST` to one of `ports`.
pub async fn serve(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    ports: &[u16],
    say: &mut impl FnMut(&str),
) -> anyhow::Result<()> {
    serve_with(stream, ports, dial, say).await
}

/// [`serve`], reaching a port with `dial`.
pub(crate) async fn serve_with<D, F, S>(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    ports: &[u16],
    dial: D,
    say: &mut impl FnMut(&str),
) -> anyhow::Result<()>
where
    D: Fn(u16) -> F,
    F: Future<Output = Option<S>>,
    S: AsyncRead + AsyncWrite + Unpin,
{
    let broke = "The desktop broke HTTP/2";
    let mut connection = match server().handshake::<_, Bytes>(stream).await {
        Ok(connection) => connection,
        Err(e) if e.is_io() => return Ok(()),
        Err(e) => return Err(e).context(broke),
    };

    // The ports nothing listened on at their last dial.
    let mut unreached = BTreeSet::new();
    let mut dials = FuturesUnordered::new();
    let mut pumps = FuturesUnordered::new();
    loop {
        tokio::select! {
            accepted = connection.accept() => {
                let (request, respond) = match accepted {
                    Some(Ok(accepted)) => accepted,
                    // The stream ended.
                    None => return Ok(()),
                    Some(Err(e)) if e.is_io() => return Ok(()),
                    Some(Err(e)) => return Err(e).context(broke),
                };
                let port = named_port(&request, ports)?;
                let dialed = dial(port);
                let dialed =
                    async move { (port, dialed.await, request, respond) };
                dials.push(dialed);
            }
            Some((port, socket, request, mut respond)) = dials.next() => {
                let Some(socket) = socket else {
                    if unreached.insert(port) {
                        let nothing = "Nothing listens on localhost";
                        say(&format!("{nothing}:{port} here."));
                    }
                    let bad_gateway = response(StatusCode::BAD_GATEWAY);
                    let _ = respond.send_response(bad_gateway, true);
                    continue;
                };
                unreached.remove(&port);
                let ok = response(StatusCode::OK);
                if let Ok(send) = respond.send_response(ok, false) {
                    pumps.push(pump(socket, send, request.into_body()));
                }
            }
            Some(()) = pumps.next() => (),
        }
    }
}

/// The port `request` is for, if it is a `POST` to one of `ports`.
fn named_port(
    request: &http::Request<RecvStream>,
    ports: &[u16],
) -> anyhow::Result<u16> {
    if request.method() != Method::POST {
        bail!("The desktop opened a stream that isn't a POST");
    }
    let path = request.uri().path();
    let port = path.strip_prefix('/').and_then(|port| port.parse().ok());
    match port {
        Some(port) if ports.contains(&port) => Ok(port),
        _ => bail!("The desktop asked for a port this forward doesn't name"),
    }
}

/// A connection to `port` on this machine's loopback, `127.0.0.1` and then
/// `::1`, within [`DIAL_TIMEOUT`]; `None` if nothing listens there.
async fn dial(port: u16) -> Option<TcpStream> {
    let dialing = async {
        let v4 = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await;
        match v4 {
            Ok(socket) => Some(socket),
            Err(_) =>
                TcpStream::connect((Ipv6Addr::LOCALHOST, port)).await.ok(),
        }
    };
    let socket = tokio::time::timeout(DIAL_TIMEOUT, dialing).await.ok()??;
    let _ = socket.set_nodelay(true);
    Some(socket)
}

fn response(status: StatusCode) -> http::Response<()> {
    let mut response = http::Response::new(());
    *response.status_mut() = status;
    response
}

/// Carries bytes between `socket` and an HTTP/2 stream, sent on `send` and
/// received on `recv`, both ways until both have ended. Each way's end is
/// passed on as it comes, so that a half-closed connection stays so. An
/// error either way resets the stream, and the socket closes.
async fn pump(
    socket: impl AsyncRead + AsyncWrite + Unpin,
    mut send: SendStream<Bytes>,
    mut recv: RecvStream,
) {
    let (reader, writer) = tokio::io::split(socket);
    let up = send_all(reader, &mut send);
    let down = receive_all(&mut recv, writer);
    if tokio::try_join!(up, down).is_err() {
        send.send_reset(Reason::CANCEL);
    }
}

/// Sends what `reader` reads on `send`, [`MAX_READ`] bytes at most at a
/// time, each part once the stream's window has room for it, then the
/// stream's end at the reader's.
async fn send_all(
    mut reader: impl AsyncRead + Unpin,
    send: &mut SendStream<Bytes>,
) -> anyhow::Result<()> {
    let mut buf = vec![0; MAX_READ];
    loop {
        let len = reader.read(&mut buf).await?;
        if len == 0 {
            send.send_data(Bytes::new(), true)?;
            return Ok(());
        }
        let mut data = Bytes::copy_from_slice(&buf[..len]);
        while !data.is_empty() {
            send.reserve_capacity(data.len());
            let room = poll_fn(|cx| send.poll_capacity(cx)).await;
            let room = room.context("The stream was reset")??;
            let part = data.split_to(room.min(data.len()));
            if !part.is_empty() {
                send.send_data(part, false)?;
            }
        }
    }
}

/// Writes what `recv` receives to `writer`, then shuts `writer` down at the
/// stream's end.
async fn receive_all(
    recv: &mut RecvStream,
    mut writer: impl AsyncWrite + Unpin,
) -> anyhow::Result<()> {
    while let Some(data) = recv.data().await {
        let data = data?;
        writer.write_all(&data).await?;
        // Only once written, so that a reader that stalls holds the
        // stream's window and no more.
        recv.flow_control().release_capacity(data.len())?;
    }
    writer.shutdown().await?;
    Ok(())
}

/// HTTP/2's client, the service's, within the forward's bounds.
fn client() -> h2::client::Builder {
    let mut builder = h2::client::Builder::new();
    builder
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_concurrent_streams(MAX_STREAMS)
        .max_header_list_size(MAX_HEADERS)
        .enable_push(false);
    builder
}

/// HTTP/2's server, the CLI's, within the forward's bounds. It never pushes.
fn server() -> h2::server::Builder {
    let mut builder = h2::server::Builder::new();
    builder
        .initial_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_concurrent_streams(MAX_STREAMS)
        .max_header_list_size(MAX_HEADERS);
    builder
}

/// A port the desktop can't listen on, as a refusal.
fn unbound(port: u16, error: io::Error) -> StepError {
    let msg = format!("The desktop can't listen on port {port}: {error}");
    StepError::new(ErrorKind::Refused, msg)
}
