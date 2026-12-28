//! Reaches teammates on other networks, without a server of our own.
//!
//! iroh opens a direct connection through the routers of both sides. Public
//! relay servers of its makers help them find each other, and pass on the
//! traffic if no direct way exists. Everything here carries connections that
//! `remote` encrypts and authenticates once more, so the address of a computer
//! only says where it is and allows nothing.
use crate::settings::GroupKey;
use anyhow::{ensure, Context, Result};
use iroh::endpoint::{presets, Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::runtime::Runtime;
use tokio::time::timeout;

const PROTOCOL: &[u8] = b"parapar/remote/1";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const STREAM_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the last words of a connection may take.
const END_TIMEOUT: Duration = Duration::from_secs(5);
/// Another relay server for tests, set when Parapar is built.
const TEST_RELAY: Option<&str> = option_env!("PARAPAR_RELAY");

pub struct Internet {
    endpoint: Endpoint,
    relay: Option<RelayUrl>,
    /// None only while it is being dropped.
    runtime: Option<Runtime>,
}

/// Whether this is the address of a computer on the internet, and not an IP
/// address or a name.
pub fn is_address(text: &str) -> bool {
    text.trim().parse::<EndpointId>().is_ok()
}

/// The address that belongs to a secret key.
pub fn address(key: &GroupKey) -> String {
    SecretKey::from_bytes(&key.0).public().to_string()
}

impl Internet {
    /// `accept` gets every incoming connection, on a thread of its own.
    pub fn start(key: &GroupKey, accept: impl Fn(TcpStream) + Send + Sync + 'static) -> Result<Self> {
        Self::start_with(key, TEST_RELAY, accept)
    }

    fn start_with(
        key: &GroupKey,
        relay: Option<&str>,
        accept: impl Fn(TcpStream) + Send + Sync + 'static,
    ) -> Result<Self> {
        let relay: Option<RelayUrl> = relay.map(str::parse).transpose()?;
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let builder = match &relay {
            Some(relay) => Endpoint::builder(presets::Minimal).relay_mode(RelayMode::custom([relay.clone()])),
            None => Endpoint::builder(presets::N0),
        };
        let builder = builder.secret_key(SecretKey::from_bytes(&key.0)).alpns(vec![PROTOCOL.to_vec()]);
        let endpoint = runtime.block_on(builder.bind()).context("cannot use the network")?;
        runtime.spawn(listen(endpoint.clone(), Arc::new(accept)));
        Ok(Self { endpoint, relay, runtime: Some(runtime) })
    }

    /// Whether others can find this computer.
    pub fn is_online(&self) -> bool {
        self.endpoint.addr().relay_urls().next().is_some()
    }

    /// Opens a connection. The end of the returned stream is here, so it can be
    /// used like one to a computer on the same network.
    pub fn connect(&self, address: &str) -> Result<TcpStream> {
        let runtime = self.runtime.as_ref().context("it is switched off")?;
        let mut target = EndpointAddr::new(address.trim().parse().context("this is not an internet address")?);
        ensure!(target.id != self.endpoint.id(), "this is the same computer");
        if let Some(relay) = &self.relay {
            target = target.with_relay_url(relay.clone());
        }
        let endpoint = self.endpoint.clone();
        runtime.block_on(async move {
            let open = async {
                let connection = endpoint.connect(target, PROTOCOL).await?;
                let (send, receive) = connection.open_bi().await?;
                anyhow::Ok((connection, send, receive))
            };
            let opened = timeout(CONNECT_TIMEOUT, open).await.map_err(anyhow::Error::from).flatten();
            let (connection, send, receive) = opened.context("cannot be found on the internet")?;
            let (ours, theirs) = local_pair()?;
            tokio::spawn(carry(connection, send, receive, theirs));
            Ok(ours)
        })
    }
}

impl Drop for Internet {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            // The timer has to be made inside the runtime.
            let _ = runtime.block_on(async { timeout(END_TIMEOUT, self.endpoint.close()).await });
            runtime.shutdown_background();
        }
    }
}

async fn listen(endpoint: Endpoint, accept: Arc<impl Fn(TcpStream) + Send + Sync + 'static>) {
    while let Some(incoming) = endpoint.accept().await {
        let accept = accept.clone();
        tokio::spawn(async move {
            let open = async {
                let connection = incoming.await?;
                let (send, receive) = connection.accept_bi().await?;
                anyhow::Ok((connection, send, receive))
            };
            let Ok(Ok((connection, send, receive))) = timeout(STREAM_TIMEOUT, open).await else { return };
            let Ok((ours, theirs)) = local_pair() else { return };
            std::thread::spawn(move || accept(ours));
            carry(connection, send, receive, theirs).await;
        });
    }
}

/// Two connected streams inside this computer. The rest of Parapar works with
/// blocking streams that can be closed from another thread.
fn local_pair() -> Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let ours = TcpStream::connect(listener.local_addr()?)?;
    let (theirs, from) = listener.accept()?;
    ensure!(from == ours.local_addr()?, "another program connected first");
    theirs.set_nodelay(true)?;
    theirs.set_nonblocking(true)?;
    Ok((ours, theirs))
}

/// Passes data on in both directions until both have ended.
async fn carry(connection: Connection, mut send: SendStream, mut receive: RecvStream, stream: TcpStream) {
    let Ok(stream) = tokio::net::TcpStream::from_std(stream) else { return };
    let (mut read, mut write) = stream.into_split();
    let mut outgoing = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut read, &mut send).await;
        let _ = send.finish();
        // Closing the connection earlier would lose what is on its way.
        let _ = timeout(END_TIMEOUT, send.stopped()).await;
    });
    let mut incoming = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut receive, &mut write).await;
        let _ = write.shutdown().await;
    });
    tokio::select! {
        _ = &mut outgoing => { let _ = timeout(END_TIMEOUT, &mut incoming).await; }
        _ = &mut incoming => { let _ = timeout(END_TIMEOUT, &mut outgoing).await; }
    }
    // Whatever is left would keep the local stream open.
    outgoing.abort();
    incoming.abort();
    connection.close(0u32.into(), b"");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_told_apart_from_names() {
        let own = address(&GroupKey([5; 32]));
        assert!(is_address(&own) && is_address(&format!(" {own}\n")));
        for text in ["192.168.1.5", "desk.local", "desk:47810", ""] {
            assert!(!is_address(text), "{text}");
        }
    }

    #[test]
    fn a_missing_computer_is_reported() {
        let internet = Internet::start_with(&GroupKey([6; 32]), Some("http://127.0.0.1:9"), |_| ()).unwrap();
        assert!(!internet.is_online());
        assert!(internet.connect(&address(&GroupKey([6; 32]))).unwrap_err().to_string().contains("same computer"));
        assert!(internet.connect("desk").is_err());
    }
}
