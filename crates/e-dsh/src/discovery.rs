use std::time::Duration;

use e_runtime::{agent::ModelProvider, RuntimeError, RuntimeErrorKind};
use futures_util::{SinkExt, StreamExt};
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

use crate::{
    dsh_env::{current_dsh_home, BRIDGE_TOKEN_FILE, PROFILE_NAME},
    protocol::{ClientMessage, ServerMessage},
    setup::{read_limited_text, require_ready},
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_FRAME: usize = 4096;

/// Probe the configured bridge and dedicated profile without attaching any
/// session. `Ok(vec![])` offers only the backend default: DSH has no detached
/// catalog on this connection. The pong is unauthenticated; token acceptance
/// and the session's actual default route are verified only on activation.
pub async fn discover_models(url: &str) -> Result<Vec<ModelProvider>, RuntimeError> {
    timeout(PROBE_TIMEOUT, probe(url))
        .await
        .map_err(|_| unavailable("DSH model discovery timed out"))?
}

async fn probe(url: &str) -> Result<Vec<ModelProvider>, RuntimeError> {
    tokio::task::spawn_blocking(|| {
        let home = current_dsh_home();
        require_ready(&home)
            .map_err(|error| RuntimeError::new(RuntimeErrorKind::Rejected, error.to_string()))?;
        if !read_limited_text(&home.join(BRIDGE_TOKEN_FILE), MAX_FRAME)
            .is_ok_and(|text| !text.trim().is_empty())
        {
            return Err(unavailable("DSH bridge token is not ready"));
        }
        Ok(())
    })
    .await
    .map_err(|_| unavailable("Could not check the DSH profile"))??;

    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let (mut ws, _) = connect_async_with_config(url, Some(config), false)
        .await
        .map_err(|_| unavailable("Could not connect to the configured DSH bridge"))?;
    let ping = ClientMessage::Ping
        .to_wire()
        .map_err(|_| unavailable("Could not encode the DSH bridge probe"))?;
    ws.send(Message::Text(ping.into()))
        .await
        .map_err(|_| unavailable("Could not send the DSH bridge probe"))?;
    for _ in 0..8 {
        match ws.next().await {
            Some(Ok(Message::Text(text)))
                if matches!(ServerMessage::from_wire(&text), Some(ServerMessage::Pong)) =>
            {
                // A close handshake is unnecessary for an unattached socket.
                return Ok(Vec::new());
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {
                ws.flush()
                    .await
                    .map_err(|_| unavailable("DSH bridge disconnected during discovery"))?;
            }
            _ => break,
        }
    }
    Err(unavailable(
        "The configured DSH endpoint did not return a bridge pong",
    ))
}

fn unavailable(message: &str) -> RuntimeError {
    RuntimeError::new(
        RuntimeErrorKind::Transport,
        format!(
            "{message}. Start or restart `dsh --profile {PROFILE_NAME}` for detached discovery."
        ),
    )
}
