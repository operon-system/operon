mod discovery;
mod page_ops;

use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, error, warn};

pub use discovery::{PageTabInfo, TargetInfo};
pub use page_ops::ScreenshotCapture;

#[derive(Serialize)]
struct CdpRequest {
    id: u64,
    method: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    params: Value,
}

#[derive(Deserialize)]
struct CdpResponse {
    id: Option<u64>,
    result: Option<Value>,
    error: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

pub type PendingRequestMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct CdpConnection {
    next_id: AtomicU64,
    outbound_tx: mpsc::Sender<Message>,
    pending_requests: PendingRequestMap,
    event_tx: broadcast::Sender<(String, Value)>,
    reader_handle: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for CdpConnection {
    fn drop(&mut self) {
        let _ = self.outbound_tx.try_send(Message::Close(None));
        if let Some(handle) = self.reader_handle.take() {
            handle.abort();
        }
    }
}

impl CdpConnection {
    /// Subscribes to asynchronous CDP events emitted over this WebSocket connection.
    pub fn subscribe_events(&self) -> broadcast::Receiver<(String, Value)> {
        self.event_tx.subscribe()
    }

    /// Connects to a Chrome DevTools Protocol WebSocket URL.
    pub async fn connect(ws_url: &str) -> Result<Arc<Self>, String> {
        let (ws_stream, _) = tokio::time::timeout(Duration::from_secs(10), connect_async(ws_url))
            .await
            .map_err(|_| format!("Timed out connecting to CDP WebSocket {}", ws_url))?
            .map_err(|e| format!("Failed to connect to CDP WebSocket {}: {}", ws_url, e))?;

        let (mut write, mut read) = ws_stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::channel::<Message>(256);
        let close_notify = Arc::new(tokio::sync::Notify::new());
        let (event_tx, _) = broadcast::channel::<(String, Value)>(256);
        let pending = Arc::new(Mutex::new(HashMap::<
            u64,
            oneshot::Sender<Result<Value, String>>,
        >::new()));

        let close_wait = Arc::clone(&close_notify);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = close_wait.notified() => break,
                    maybe_msg = outbound_rx.recv() => {
                        let Some(msg) = maybe_msg else { break };
                        if let Err(e) = write.send(msg).await {
                            warn!("CDP WebSocket outbound send error: {}", e);
                            break;
                        }
                    }
                }
            }
        });

        let pending_reader = Arc::clone(&pending);
        let event_tx_reader = event_tx.clone();
        let close_signal = Arc::clone(&close_notify);
        let reader_handle = tokio::spawn(async move {
            while let Some(msg_res) = read.next().await {
                match msg_res {
                    Ok(Message::Text(text)) => {
                        if let Ok(resp) = serde_json::from_str::<CdpResponse>(&text) {
                            if let Some(id) = resp.id {
                                let mut map = pending_reader.lock().await;
                                if let Some(sender) = map.remove(&id) {
                                    if let Some(err) = resp.error {
                                        let _ = sender.send(Err(err.to_string()));
                                    } else {
                                        let res = resp.result.unwrap_or(Value::Null);
                                        let _ = sender.send(Ok(res));
                                    }
                                }
                            } else if let Some(method) = resp.method {
                                debug!("CDP Event received: {}", method);
                                let _ = event_tx_reader
                                    .send((method, resp.params.unwrap_or(Value::Null)));
                            }
                        }
                    }
                    Ok(Message::Close(_)) => {
                        debug!("CDP connection closed by remote browser");
                        break;
                    }
                    Err(tokio_tungstenite::tungstenite::Error::Protocol(
                        tokio_tungstenite::tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
                    ))
                    | Err(tokio_tungstenite::tungstenite::Error::AlreadyClosed)
                    | Err(tokio_tungstenite::tungstenite::Error::ConnectionClosed) => {
                        debug!("CDP WebSocket closed without handshake by remote browser");
                        break;
                    }
                    Err(e) => {
                        error!("CDP read error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
            close_signal.notify_waiters();
            pending_reader.lock().await.clear();
        });

        Ok(Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound_tx,
            pending_requests: pending,
            event_tx,
            reader_handle: Some(reader_handle),
        }))
    }

    /// Sends a graceful WebSocket Close frame to the remote Chromium target.
    pub fn close(&self) {
        let _ = self.outbound_tx.try_send(Message::Close(None));
    }

    #[cfg(test)]
    pub(crate) fn dummy_for_test() -> Arc<Self> {
        let (outbound_tx, _outbound_rx) = mpsc::channel(256);
        let (event_tx, _) = broadcast::channel(8);
        Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound_tx,
            pending_requests: Arc::new(Mutex::new(HashMap::new())),
            event_tx,
            reader_handle: None,
        })
    }

    /// Sends a raw CDP command and waits for its matched JSON-RPC response.
    pub async fn send_command(&self, method: &str, params: Value) -> Result<Value, String> {
        struct PendingCleanup<'a> {
            map: &'a PendingRequestMap,
            id: u64,
            armed: bool,
        }
        impl Drop for PendingCleanup<'_> {
            fn drop(&mut self) {
                if !self.armed {
                    return;
                }
                if let Ok(mut map) = self.map.try_lock() {
                    map.remove(&self.id);
                } else {
                    let map = Arc::clone(self.map);
                    let id = self.id;
                    tokio::spawn(async move {
                        map.lock().await.remove(&id);
                    });
                }
            }
        }

        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let req = CdpRequest {
            id,
            method: method.to_string(),
            params,
        };

        let req_json = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        let (tx, rx) = oneshot::channel();

        {
            let mut map = self.pending_requests.lock().await;
            map.insert(id, tx);
        }
        let mut cleanup = PendingCleanup {
            map: &self.pending_requests,
            id,
            armed: true,
        };

        match tokio::time::timeout(
            Duration::from_secs(5),
            self.outbound_tx.send(Message::Text(req_json.into())),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                cleanup.armed = false;
                self.pending_requests.lock().await.remove(&id);
                return Err(format!("Failed to enqueue CDP message: {}", e));
            }
            Err(_) => {
                cleanup.armed = false;
                self.pending_requests.lock().await.remove(&id);
                return Err("Timed out enqueueing CDP message (backpressure)".to_string());
            }
        }

        match tokio::time::timeout(Duration::from_secs(15), rx).await {
            Ok(Ok(res)) => {
                cleanup.armed = false;
                res
            }
            Ok(Err(_)) => {
                cleanup.armed = false;
                Err("CDP response channel dropped".to_string())
            }
            Err(_) => {
                cleanup.armed = false;
                self.pending_requests.lock().await.remove(&id);
                Err(format!("CDP command '{}' timed out after 15s", method))
            }
        }
    }
}
