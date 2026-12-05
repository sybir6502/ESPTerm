//! Łącze SSH: TCP przez Wi-Fi + klient z crates/ssh.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use anyhow::{anyhow, Context};
use session::{SshAuth, SshSettings};

use super::Transport;

pub struct SshTransport {
    client: ::ssh::Client<TcpStream>,
    summary: String,
    keepalive: Option<Duration>,
    status: Vec<String>,
}

/// Dane logowania przygotowane przed połączeniem (hasło wpisane przez
/// użytkownika albo klucz wczytany z karty).
pub enum Credentials {
    Password(String),
    Key(::ssh::PrivateKey),
}

impl SshTransport {
    pub fn open(
        s: &SshSettings,
        term: &str,
        cols: u32,
        rows: u32,
        credentials: Credentials,
        status: &mut dyn FnMut(&str),
    ) -> anyhow::Result<Self> {
        status(&format!("Łączę z {}:{}…", s.host, s.port));
        let addrs: Vec<_> = (s.host.as_str(), s.port)
            .to_socket_addrs()
            .with_context(|| format!("nie znam adresu {}", s.host))?
            .collect();
        let mut stream = None;
        let mut last_err = None;
        for a in &addrs {
            match TcpStream::connect_timeout(a, Duration::from_secs(10)) {
                Ok(st) => {
                    stream = Some(st);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let stream = stream.ok_or_else(|| match last_err {
            Some(e) => anyhow!("{}:{}: {e}", s.host, s.port),
            None => anyhow!("{}: brak adresu", s.host),
        })?;
        stream.set_nodelay(true)?;
        stream.set_nonblocking(true)?;

        status("SSH: wymiana kluczy i logowanie…");
        let (password, key) = match credentials {
            Credentials::Password(p) => (Some(p), None),
            Credentials::Key(k) => (None, Some(k)),
        };
        let client = ::ssh::Client::connect(
            stream,
            ::ssh::Options {
                user: s.user.clone(),
                term: term.to_string(),
                cols,
                rows,
                password,
                key,
                known_host_key: s.host_key.clone(),
                timeout: Duration::from_secs(30),
            },
        )?;
        let mut me = SshTransport {
            summary: format!("SSH {}@{}:{}", s.user, s.host, s.port),
            keepalive: (s.keepalive_secs > 0).then(|| Duration::from_secs(s.keepalive_secs.into())),
            status: Vec::new(),
            client,
        };
        me.status.extend(me.client.take_notices());
        Ok(me)
    }

    /// Odcisk klucza serwera, jeśli jest nowy i trzeba go zapisać w sesji.
    pub fn new_host_key(&self) -> Option<String> {
        self.client
            .host_key_is_new()
            .then(|| self.client.host_key().map(str::to_string))
            .flatten()
    }

    pub fn add_status(&mut self, text: String) {
        self.status.push(text);
    }
}

impl Transport for SshTransport {
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> anyhow::Result<usize> {
        if let Some(idle) = self.keepalive {
            self.client.keepalive(idle)?;
        }
        Ok(self
            .client
            .read(buf, Duration::from_millis(timeout_ms.into()))?)
    }

    fn write_all(&mut self, data: &[u8]) -> anyhow::Result<()> {
        Ok(self.client.write_all(data)?)
    }

    fn describe(&self) -> String {
        self.summary.clone()
    }

    fn take_status(&mut self) -> Option<String> {
        self.status.extend(self.client.take_notices());
        (!self.status.is_empty()).then(|| self.status.drain(..).collect::<Vec<_>>().join("\r\n"))
    }
}

/// Wczytuje klucz prywatny z katalogu `keys/` na karcie.
pub fn load_key(
    store: &session::Store,
    auth: &SshAuth,
) -> anyhow::Result<Option<::ssh::PrivateKey>> {
    let SshAuth::Key { file } = auth else {
        return Ok(None);
    };
    let path = store.key_path(file)?;
    let data =
        std::fs::read(&path).with_context(|| format!("nie mogę odczytać {}", path.display()))?;
    Ok(Some(::ssh::load_key(&data)?))
}
