//! A running scan: the relay on its own runtime, the decoder on its own thread
//! (deriving the session key takes a while and must not delay the game's traffic).

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::runtime::Runtime;
use tokio::sync::mpsc;

use crate::decoder::{Decoder, Progress};
use crate::relay::{self, Datagram, Traffic};

#[derive(Default)]
struct Results {
    progress: Progress,
    export: Option<String>,
}

#[derive(Serialize)]
struct Status<'a> {
    #[serde(flatten)]
    progress: &'a Progress,
    has_export: bool,
    tcp: u64,
    udp: u64,
    game: u64,
    failed: u64,
}

pub struct Engine {
    runtime: Option<Runtime>,
    results: Arc<Mutex<Results>>,
    traffic: Arc<Traffic>,
}

impl Engine {
    /// `device` is built inside the runtime, as async file descriptors require.
    pub fn start<D, F>(device: F) -> Result<Self>
    where
        D: AsyncRead + AsyncWrite + Unpin + Send + 'static,
        F: FnOnce() -> std::io::Result<D>,
    {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let results = Arc::new(Mutex::new(Results::default()));
        let traffic = Arc::new(Traffic::default());

        let decoder = Decoder::new()?;
        let (tap, datagrams) = mpsc::unbounded_channel();
        let shared = results.clone();
        std::thread::Builder::new()
            .name("decoder".into())
            .spawn(move || decode(decoder, datagrams, &shared))?;

        let device = {
            let _context = runtime.enter();
            device()?
        };
        runtime.spawn(relay::run(device, tap, traffic.clone()));
        Ok(Self { runtime: Some(runtime), results, traffic })
    }

    /// Closes the VPN interface. Results stay available.
    pub fn stop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }

    pub fn status(&self) -> String {
        let results = self.results.lock().unwrap_or_else(PoisonError::into_inner);
        serde_json::to_string(&Status {
            progress: &results.progress,
            has_export: results.export.is_some(),
            tcp: self.traffic.tcp.load(Relaxed),
            udp: self.traffic.udp.load(Relaxed),
            game: self.traffic.game.load(Relaxed),
            failed: self.traffic.failed.load(Relaxed),
        })
        .expect("plain data")
    }

    pub fn export(&self) -> Option<String> {
        self.results.lock().unwrap_or_else(PoisonError::into_inner).export.clone()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Ends when the relay, the only sender, is gone.
fn decode(mut decoder: Decoder, mut datagrams: mpsc::UnboundedReceiver<Datagram>, results: &Mutex<Results>) {
    while let Some((direction, payload)) = datagrams.blocking_recv() {
        let export = decoder.datagram(direction, payload);
        let mut results = results.lock().unwrap_or_else(PoisonError::into_inner);
        results.progress.clone_from(&decoder.progress);
        if export.is_some() {
            results.export = export;
        }
    }
}
