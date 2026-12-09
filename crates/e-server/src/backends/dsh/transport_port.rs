use std::future::Future;

use tokio::sync::mpsc;

use super::protocol::ClientMessage;

pub trait BridgeTransportPort {
    fn send_message(
        &self,
        message: ClientMessage,
    ) -> impl Future<Output = Result<(), String>> + Send;

    fn send_request(
        &self,
        request: e_runtime::AgentRequest,
    ) -> impl Future<Output = Result<(), String>> + Send
    where
        Self: Sync,
    {
        async move {
            self.send_message(super::bridge::adapter::agent_request_to_client(request)?)
                .await
        }
    }
}

impl BridgeTransportPort for mpsc::Sender<ClientMessage> {
    fn send_message(
        &self,
        message: ClientMessage,
    ) -> impl Future<Output = Result<(), String>> + Send {
        async move {
            self.send(message)
                .await
                .map_err(|_| "bridge outbound channel closed".to_owned())
        }
    }
}
