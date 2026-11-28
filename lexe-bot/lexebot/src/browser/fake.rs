//! A browser for tests, which answers the driver's commands as Chromium
//! does, over the connections a [`MemoryComputer`] hands out, and starts
//! when the driver runs its start script.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use futures_util::{SinkExt, StreamExt};
use lexe_bot_agent::{
    computer::{ComputerError, Connection, Exec, ExitStatus},
    test_utils::{ExecOutput, MemoryComputer},
};
use lexe_bot_core::session::ComputerState;
use serde_json::{Value, json};
use tokio::{io::DuplexStream, task::JoinHandle};
use tokio_tungstenite::tungstenite::Message;

/// A fake browser, which a [`MemoryComputer`] runs.
#[derive(Clone, Default)]
pub struct FakeBrowser(Arc<Mutex<Fake>>);

/// A page a [`FakeBrowser`] shows at an address.
#[derive(Clone)]
pub struct Site {
    pub title: String,
    /// Its accessibility tree's nodes.
    pub nodes: Value,
}

#[derive(Default)]
struct Fake {
    /// Its DevTools port, while it runs.
    port: Option<u16>,
    starts: usize,
    closes: usize,
    /// Its tabs: their targets, and their addresses.
    tabs: Vec<(String, String)>,
    /// How many tabs it has opened, and documents it has loaded.
    opened: usize,
    loads: usize,
    sites: HashMap<String, Site>,
    /// The addresses that are downloads.
    downloads: Vec<String>,
    methods: Vec<String>,
    connections: Vec<JoinHandle<()>>,
}

impl FakeBrowser {
    /// Its port while it runs; the next start's is one more.
    const FIRST_PORT: u16 = 40000;
    const PATH: &str = "/devtools/browser/fake";

    /// A browser on a ready computer, which runs it.
    pub fn on_computer() -> (Self, Arc<MemoryComputer>) {
        let browser = Self::default();
        let computer = Arc::new(MemoryComputer::new(ComputerState::Ready));
        let starting = browser.clone();
        computer.on_exec(move |exec| starting.exec(exec));
        let connecting = browser.clone();
        computer.on_connect(move |port| {
            let stream = connecting.connect(port)?;
            Ok(Box::new(stream) as Connection)
        });
        (browser, computer)
    }

    /// Shows `site` at `url`.
    pub fn serve(&self, url: &str, site: Site) {
        self.0.lock().unwrap().sites.insert(url.to_owned(), site);
    }

    /// Has `url` be a download.
    pub fn serve_download(&self, url: &str) {
        self.0.lock().unwrap().downloads.push(url.to_owned());
    }

    /// Starts it as a person would, without the driver.
    pub fn run(&self) -> u16 {
        self.0.lock().unwrap().start()
    }

    /// Kills it, cutting its connections.
    pub fn die(&self) {
        self.0.lock().unwrap().stop();
    }

    /// Closes its tabs, as a person would.
    pub fn close_tabs(&self) {
        self.0.lock().unwrap().tabs.clear();
    }

    /// `DevToolsActivePort`'s text for `port`.
    pub fn port_file(port: u16) -> String {
        format!("{port}\n{}", Self::PATH)
    }

    pub fn starts(&self) -> usize {
        self.0.lock().unwrap().starts
    }

    pub fn closes(&self) -> usize {
        self.0.lock().unwrap().closes
    }

    pub fn is_running(&self) -> bool {
        self.0.lock().unwrap().port.is_some()
    }

    /// The methods it was sent, in order.
    pub fn methods(&self) -> Vec<String> {
        self.0.lock().unwrap().methods.clone()
    }

    /// Runs the driver's start script, as `sh` would.
    fn exec(&self, exec: &Exec) -> ExecOutput {
        let output = |stdout: String, status| ExecOutput {
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
            status,
        };
        if exec.argv.first().map(String::as_str) != Some("sh") {
            return output(String::new(), ExitStatus::Code(1));
        }
        let port = self.0.lock().unwrap().start();
        output(Self::port_file(port), ExitStatus::Code(0))
    }

    fn connect(&self, port: u16) -> Result<DuplexStream, ComputerError> {
        let mut fake = self.0.lock().unwrap();
        if fake.port != Some(port) {
            let why = format!("Can't connect to port {port}: refused");
            return Err(ComputerError::Other(why));
        }
        let (client, server) = tokio::io::duplex(1 << 20);
        let serving =
            tokio::spawn(Self::serve_connection(self.clone(), server));
        fake.connections.push(serving);
        Ok(client)
    }

    async fn serve_connection(self, stream: DuplexStream) {
        let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await
        else {
            return;
        };
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let command = serde_json::from_str::<Value>(&text).unwrap();
            let (messages, closing) = self.0.lock().unwrap().answer(&command);
            for message in messages {
                let message = Message::text(message.to_string());
                if socket.send(message).await.is_err() {
                    return;
                }
            }
            if closing {
                self.0.lock().unwrap().stop();
                return;
            }
        }
    }
}

impl Fake {
    fn start(&mut self) -> u16 {
        self.stop();
        let port = FakeBrowser::FIRST_PORT + self.starts as u16;
        self.starts += 1;
        self.port = Some(port);
        // Its tabs, restored, or a new tab's.
        if self.tabs.is_empty() {
            self.open_tab("chrome://newtab/");
        }
        port
    }

    fn stop(&mut self) {
        self.port = None;
        for connection in self.connections.drain(..) {
            connection.abort();
        }
    }

    fn open_tab(&mut self, url: &str) -> String {
        self.opened += 1;
        let target = format!("t{}", self.opened);
        self.tabs.push((target.clone(), url.to_owned()));
        target
    }

    fn tab_mut(&mut self, session: &str) -> Option<&mut (String, String)> {
        let target = session.strip_prefix("s-")?;
        self.tabs.iter_mut().find(|(id, _)| id == target)
    }

    /// What it sends for `command`, and whether it then closes.
    fn answer(&mut self, command: &Value) -> (Vec<Value>, bool) {
        let id = command["id"].clone();
        let method = command["method"].as_str().unwrap_or_default();
        let params = &command["params"];
        let session = command["sessionId"].as_str().unwrap_or_default();
        self.methods.push(method.to_owned());
        let result = |result: Value| json!({ "id": id, "result": result });
        let error = |message: &str| {
            let error = json!({ "code": -32000, "message": message });
            json!({ "id": id, "error": error })
        };
        let info = |(target, url): &(String, String),
                    sites: &HashMap<String, Site>| {
            let title = sites.get(url).map_or(url.as_str(), |s| &s.title);
            json!({
                "targetId": target,
                "type": "page",
                "title": title,
                "url": url,
            })
        };

        let answer = match method {
            "Browser.close" => {
                self.closes += 1;
                return (vec![result(json!({}))], true);
            }
            "Target.getTargets" => {
                let infos = self.tabs.iter().map(|tab| info(tab, &self.sites));
                result(json!({ "targetInfos": infos.collect::<Vec<_>>() }))
            }
            "Target.getTargetInfo" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                match self.tabs.iter().find(|(id, _)| id == target) {
                    Some(tab) =>
                        result(json!({ "targetInfo": info(tab, &self.sites) })),
                    None => error("No target with given id found"),
                }
            }
            "Target.createTarget" => {
                let url = params["url"].as_str().unwrap_or_default();
                let target = self.open_tab(url);
                result(json!({ "targetId": target }))
            }
            "Target.attachToTarget" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                result(json!({ "sessionId": format!("s-{target}") }))
            }
            "Page.navigate" =>
                return (self.navigate(id, session, params), false),
            "Page.getFrameTree" => match self.tab_mut(session) {
                Some((target, url)) => {
                    let frame = json!({
                        "id": target, "loaderId": "l", "url": url,
                        "mimeType": "text/html",
                    });
                    result(json!({ "frameTree": { "frame": frame } }))
                }
                None => error("Session with given id not found"),
            },
            "Accessibility.getFullAXTree" => {
                let url = self.tab_mut(session).map(|(_, url)| url.clone());
                let site = url.and_then(|url| self.sites.get(&url));
                let nodes = site.map_or(json!([]), |site| site.nodes.clone());
                result(json!({ "nodes": nodes }))
            }
            "DOM.describeNode" => {
                let node = json!({ "nodeName": "INPUT", "attributes": [] });
                result(json!({ "node": node }))
            }
            "Browser.setDownloadBehavior"
            | "Page.enable"
            | "Page.setLifecycleEventsEnabled"
            | "Target.setAutoAttach" => result(json!({})),
            method => error(&format!("'{method}' wasn't found")),
        };
        (vec![answer], false)
    }

    /// What a navigation of `session`'s tab sends: its answer, then the
    /// steps of the new document's load.
    fn navigate(
        &mut self,
        id: Value,
        session: &str,
        params: &Value,
    ) -> Vec<Value> {
        let url = params["url"].as_str().unwrap_or_default().to_owned();
        if self.downloads.contains(&url) {
            let result = json!({
                "frameId": "f",
                "isDownload": true,
                "errorText": "net::ERR_ABORTED",
            });
            let params = json!({
                "frameId": "f",
                "guid": "g",
                "url": url,
                "suggestedFilename": "report.pdf",
            });
            let begins = json!({
                "method": "Browser.downloadWillBegin",
                "params": params,
            });
            return vec![json!({ "id": id, "result": result }), begins];
        }
        self.loads += 1;
        let loader = format!("l{}", self.loads);
        let known = self.sites.contains_key(&url);
        let Some((target, tab_url)) = self.tab_mut(session) else {
            let error = json!({
                "code": -32000,
                "message": "Session with given id not found",
            });
            return vec![json!({ "id": id, "error": error })];
        };
        if !known {
            let result = json!({
                "frameId": target,
                "loaderId": loader,
                "errorText": "net::ERR_NAME_NOT_RESOLVED",
            });
            return vec![json!({ "id": id, "result": result })];
        }
        *tab_url = url;
        let frame = target.clone();
        let result = json!({ "frameId": frame, "loaderId": loader });
        let step = |name: &str| {
            json!({
                "method": "Page.lifecycleEvent",
                "sessionId": session,
                "params": {
                    "frameId": frame,
                    "loaderId": loader,
                    "name": name,
                    "timestamp": 1.0,
                },
            })
        };
        vec![
            json!({ "id": id, "result": result }),
            step("DOMContentLoaded"),
            step("load"),
            step("networkAlmostIdle"),
        ]
    }
}
