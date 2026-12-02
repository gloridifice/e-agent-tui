use std::{io, time::Duration};

use e_agent::storage::{RunId, TaskId};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const HEADER_LIMIT: usize = 4096;
const BODY_LIMIT: usize = 100 * 1024;
const IO_LIMIT: Duration = Duration::from_secs(5);
const CONNECTIONS: usize = 8;

#[derive(Deserialize)]
pub(super) struct Call {
    pub session_id: String,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Action {
    Delegate {
        agent: String,
        prompt: String,
        call_id: String,
    },
    Status {
        task_id: String,
    },
    Cancel {
        task_id: String,
    },
    Receive,
    Receipt {
        task_id: String,
        receipt: String,
    },
}

pub(crate) struct Request {
    pub session_id: String,
    pub action: Action,
    pub reply: oneshot::Sender<Response>,
}

pub(crate) struct Response(u16, Value);

impl Response {
    pub fn ok(body: Value) -> Self {
        Self(200, body)
    }

    pub fn error(code: u16, reason: impl std::fmt::Display) -> Self {
        Self(code, json!({"error": reason.to_string()}))
    }

    pub fn run_pending() -> Self {
        Self(
            403,
            json!({"error": "Application tools require an active Pi run", "code": "parent_run_pending"}),
        )
    }
}

pub(crate) struct Bridge {
    pub launch: e_pi::process::PiAppBridge,
    token: String,
    server: JoinHandle<()>,
    requests: mpsc::Receiver<Request>,
}

impl Bridge {
    pub async fn start() -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let url = format!("http://{}/tasks", listener.local_addr()?);
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret)
            .map_err(|_| io::Error::other("Could not generate Pi bridge token"))?;
        let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let launch = e_pi::process::PiAppBridge::new(url, token.clone());
        let (send, requests) = mpsc::channel(CONNECTIONS);
        let auth = format!("Bearer {token}");
        let server = tokio::spawn(async move {
            let mut sockets = JoinSet::new();
            loop {
                tokio::select! {
                    result = listener.accept(), if sockets.len() < CONNECTIONS => {
                        let Ok((socket, _)) = result else { break };
                        sockets.spawn(serve(socket, send.clone(), auth.clone()));
                    }
                    _ = sockets.join_next(), if !sockets.is_empty() => {}
                }
            }
        });
        Ok(Self {
            launch,
            token,
            server,
            requests,
        })
    }

    pub async fn recv(&mut self) -> Request {
        match self.requests.recv().await {
            Some(request) => request,
            None => std::future::pending().await,
        }
    }

    pub fn task_id(&self, run: &RunId, call_id: &str) -> anyhow::Result<TaskId> {
        anyhow::ensure!(
            !call_id.is_empty() && call_id.len() <= 512,
            "Invalid Pi tool call identity"
        );
        let mut hash = Sha256::new();
        hash.update(self.token.as_bytes());
        hash.update(run.as_str().as_bytes());
        hash.update(call_id.as_bytes());
        let digest: String = hash.finalize()[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(TaskId::parse(&digest)?)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn serve(mut socket: TcpStream, send: mpsc::Sender<Request>, auth: String) {
    let response = match timeout(IO_LIMIT, parse(&mut socket, &auth)).await {
        Ok(Ok(Call { session_id, action })) => {
            let (reply, result) = oneshot::channel();
            if send
                .try_send(Request {
                    session_id,
                    action,
                    reply,
                })
                .is_err()
            {
                Response::error(503, "Application bridge unavailable")
            } else {
                let mut extra = [0];
                tokio::select! {
                    response = result => response.unwrap_or_else(|_| Response::error(403, "Parent binding is no longer active")),
                    _ = socket.read(&mut extra) => return,
                }
            }
        }
        Ok(Err(code)) => Response::error(
            code,
            match code {
                401 => "Bearer token missing or invalid",
                413 => "Bridge request too large",
                _ => "Invalid bridge request",
            },
        ),
        Err(_) => return,
    };
    let body = response.1.to_string();
    let reason = match response.0 {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        409 => "Conflict",
        413 => "Content Too Large",
        _ => "Service Unavailable",
    };
    let head = format!("HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", response.0, body.len());
    let _ = timeout(IO_LIMIT, async {
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(body.as_bytes()).await
    })
    .await;
}

async fn parse(socket: &mut TcpStream, auth: &str) -> Result<Call, u16> {
    let mut buffer = Vec::new();
    let mut chunk = [0; 1024];
    let end = loop {
        let n = socket.read(&mut chunk).await.map_err(|_| 400u16)?;
        if n == 0 {
            return Err(400);
        }
        let from = buffer.len().saturating_sub(3);
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(end) = buffer[from..]
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
        {
            break from + end + 4;
        }
        if buffer.len() >= HEADER_LIMIT {
            return Err(413);
        }
    };
    if end > HEADER_LIMIT {
        return Err(413);
    }
    let header = std::str::from_utf8(&buffer[..end - 4]).map_err(|_| 400u16)?;
    let mut lines = header.split("\r\n");
    if lines.next() != Some("POST /tasks HTTP/1.1") {
        return Err(400);
    }
    let mut bearer = None;
    let mut length = None;
    for line in lines {
        let (key, value) = line.split_once(':').ok_or(400u16)?;
        if key.eq_ignore_ascii_case("authorization") {
            if bearer.replace(value.trim()).is_some() {
                return Err(401);
            }
        } else if key.eq_ignore_ascii_case("content-length") {
            if length
                .replace(value.trim().parse::<usize>().map_err(|_| 400u16)?)
                .is_some()
            {
                return Err(400);
            }
        } else if key.eq_ignore_ascii_case("transfer-encoding") {
            return Err(400);
        }
    }
    if bearer != Some(auth) {
        return Err(401);
    }
    let length = length.ok_or(400u16)?;
    if length > BODY_LIMIT {
        return Err(413);
    }
    let read = buffer.len();
    if read > end + length {
        return Err(400);
    }
    buffer.resize(end + length, 0);
    socket
        .read_exact(&mut buffer[read..])
        .await
        .map_err(|_| 400u16)?;
    serde_json::from_slice(&buffer[end..]).map_err(|_| 400)
}
