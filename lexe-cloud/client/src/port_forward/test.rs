use lexe_tokio::task::LxTask;
use serde_json::json;
use tokio::{
    io::{DuplexStream, duplex},
    net::TcpSocket,
};

use super::*;
use crate::browser::MAX_REQUEST;

/// The bytes the in-memory stream between the two ends holds each way, as
/// the sealed stream's own.
const STREAM_BUF: usize = 64 << 10;

/// The CLI's end of a forward of `ports` over an in-memory stream, reaching
/// nothing: the service's end of the stream, and the CLI's end, which gives
/// how the forward ended.
fn serving(ports: &[u16]) -> (DuplexStream, LxTask<anyhow::Result<()>>) {
    let (service_end, cli_end) = duplex(STREAM_BUF);
    let ports = ports.to_vec();
    let serve = async move {
        let dial = async |_| None::<TcpStream>;
        serve_with(cli_end, &ports, dial, &mut |_| ()).await
    };
    (service_end, LxTask::spawn("the CLI's end", serve))
}

/// Opens a stream for `request` on `cli`'s end of `stream`, as a service
/// that broke the forward's rules would: how the forward ended.
async fn open(
    stream: DuplexStream,
    request: http::Request<()>,
    cli: LxTask<anyhow::Result<()>>,
) -> anyhow::Result<()> {
    let (requests, connection) = h2::client::handshake(stream).await.unwrap();
    LxTask::spawn("the service's HTTP/2", connection).detach();
    let mut requests = requests.ready().await.unwrap();
    // Held open until the forward ends, as a reset stream is no request.
    let _opened = requests.send_request(request, false).unwrap();
    cli.await.unwrap()
}

/// A stream for a port the forward doesn't name, or that isn't a `POST`,
/// ends the forward: the CLI dials nothing for it.
#[tokio::test]
async fn a_stream_for_another_port_ends_the_forward() {
    let other = http::Request::post("http://localhost/8080").body(());
    let get = http::Request::get("http://localhost/5173").body(());
    let path = http::Request::post("http://localhost/5173/x").body(());
    let wanted = [
        (other.unwrap(), "doesn't name"),
        (get.unwrap(), "isn't a POST"),
        (path.unwrap(), "doesn't name"),
    ];
    for (request, why) in wanted {
        let (stream, cli) = serving(&[5173]);
        let ended = open(stream, request, cli).await.unwrap_err();
        assert!(format!("{ended:#}").contains(why), "{ended:#}");
    }

    // A service that goes, once the forward started, ends it well.
    let (stream, cli) = serving(&[5173]);
    drop(stream);
    cli.await.unwrap().unwrap();
}

/// A service whose release predates the forward answers `unknown_step`,
/// which the CLI words as having no forward yet. Other refusals pass as
/// the service words them.
#[tokio::test]
async fn an_old_service_has_no_forward_yet() {
    let answers = [
        (
            json!({ "error": { "kind": "unknown_step", "msg": "Unknown" } }),
            "Your desktop's release has no port-forward yet",
        ),
        (
            json!({ "error": { "kind": "refused", "msg": "5173 is taken" } }),
            "5173 is taken",
        ),
    ];
    for (answer, said) in answers {
        let (mut cli, mut service) = duplex(STREAM_BUF);
        let answering = LxTask::spawn("old service", async move {
            let request = browser::recv::<Request>(&mut service, MAX_REQUEST);
            let request = request.await.unwrap().unwrap();
            browser::send(&mut service, &answer, MAX_REQUEST)
                .await
                .unwrap();
            request
        });
        let error = start(&mut cli, &[5173]).await.unwrap_err();
        assert_eq!(error.to_string(), said);
        let request = answering.await.unwrap();
        let ports = vec![5173];
        assert_eq!(request.step, Step::PortForward { ports });
    }
}

/// Binds one port on `127.0.0.1` and, where the machine has it, on `::1`,
/// and listens on neither. Each socket refuses connections until it
/// listens, and no other process can take its port meanwhile, as a port
/// only found free or held by a connection could go to another's listener.
fn bound_loopbacks() -> (TcpSocket, Option<TcpSocket>, u16) {
    loop {
        let v4 = TcpSocket::new_v4().unwrap();
        v4.bind((Ipv4Addr::LOCALHOST, 0).into()).unwrap();
        let port = v4.local_addr().unwrap().port();

        let Ok(v6) = TcpSocket::new_v6() else {
            return (v4, None, port);
        };
        match v6.bind((Ipv6Addr::LOCALHOST, port).into()) {
            Ok(()) => return (v4, Some(v6), port),
            // Another process has the port on `::1`: take another.
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => (),
            Err(_) => return (v4, None, port),
        }
    }
}

/// The CLI dials a port on `127.0.0.1`, else on `::1`, and nothing else.
#[tokio::test]
async fn dials_reach_either_loopback() {
    let (v4, v6, port) = bound_loopbacks();
    assert!(dial(port).await.is_none());

    // A machine without IPv6's loopback has only the first to show.
    if let Some(v6) = v6 {
        let _v6 = v6.listen(1).unwrap();
        let socket = dial(port).await.unwrap();
        assert!(socket.peer_addr().unwrap().ip().is_ipv6());
    }

    let _v4 = v4.listen(1).unwrap();
    let socket = dial(port).await.unwrap();
    assert!(socket.peer_addr().unwrap().ip().is_ipv4());
}
