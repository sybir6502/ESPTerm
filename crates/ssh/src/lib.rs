//! Klient SSH dla terminala: jedna sesja z pseudoterminalem i powłoką.
//!
//! Protokół robi biblioteka [`sunset`] (bez wejścia/wyjścia, napisana dla
//! mikrokontrolerów). Ten moduł karmi ją bajtami z gniazda i wystawia proste
//! API w stylu łącza szeregowego: [`Client::read`] i [`Client::write_all`].
//!
//! Gniazdo musi być nieblokujące (`set_nonblocking(true)`): pętla sama czeka
//! krótkimi drzemkami, żeby jednocześnie wysyłać i odbierać.

use std::fmt;
use std::io::{self, Read, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

use sunset::{ChanData, ChanHandle, CliEvent, Event, Pty, Runner, SignKey};

pub use sunset::SignKey as PrivateKey;

/// Parametry połączenia.
pub struct Options {
    pub user: String,
    /// Wartość `TERM` dla zdalnej powłoki.
    pub term: String,
    pub cols: u32,
    pub rows: u32,
    /// Hasło (wysyłane najwyżej raz).
    pub password: Option<String>,
    /// Klucz prywatny (próbowany przed hasłem).
    pub key: Option<SignKey>,
    /// Zapamiętany odcisk klucza serwera (`SHA256:...`); `None` = pierwsze
    /// połączenie, każdy klucz jest przyjmowany (TOFU).
    pub known_host_key: Option<String>,
    /// Ile czekać na zestawienie sesji (wymiana kluczy na ESP32 trwa ~1 s).
    pub timeout: Duration,
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Protocol(sunset::Error),
    /// Serwer przedstawił inny klucz niż zapamiętany.
    HostKeyChanged {
        expected: String,
        got: String,
    },
    /// Serwer odrzucił wszystkie dostępne metody logowania (opis: co i dlaczego).
    AuthFailed(String),
    /// Nie udało się wczytać klucza prywatnego.
    BadKey(String),
    /// Sesja nie powstała w zadanym czasie.
    Timeout,
    /// Połączenie zamknięte; kod wyjścia powłoki, jeśli serwer go podał.
    Closed(Option<u32>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "błąd sieci: {e}"),
            Error::Protocol(e) => write!(f, "błąd SSH: {e}"),
            Error::HostKeyChanged { expected, got } => write!(
                f,
                "klucz serwera się zmienił! zapamiętany {expected}, teraz {got}; \
                 jeśli to zamierzone, usuń host_key z pliku sesji"
            ),
            Error::AuthFailed(why) => write!(f, "logowanie odrzucone: {why}"),
            Error::BadKey(e) => write!(f, "klucz prywatny: {e}"),
            Error::Timeout => write!(f, "serwer nie odpowiada"),
            Error::Closed(Some(code)) => write!(f, "połączenie zakończone (kod wyjścia {code})"),
            Error::Closed(None) => write!(f, "połączenie zakończone"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<sunset::Error> for Error {
    fn from(e: sunset::Error) -> Self {
        match e {
            sunset::Error::NoAuthMethods => Error::AuthFailed(String::new()),
            e => Error::Protocol(e),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Wczytuje klucz prywatny w formacie OpenSSH (`-----BEGIN OPENSSH PRIVATE KEY-----`).
pub fn load_key(data: &[u8]) -> Result<SignKey> {
    let text =
        std::str::from_utf8(data).map_err(|_| Error::BadKey("plik nie jest tekstem".into()))?;
    let key = ssh_key::PrivateKey::from_openssh(text).map_err(|e| {
        Error::BadKey(
            if text.contains("BEGIN RSA PRIVATE KEY") || text.contains("BEGIN EC PRIVATE KEY") {
                "stary format PEM; przekonwertuj: ssh-keygen -p -f plik".into()
            } else {
                format!("nieczytelny ({e})")
            },
        )
    })?;
    if key.is_encrypted() {
        return Err(Error::BadKey(
            "klucz jest zaszyfrowany hasłem; zdejmij je: ssh-keygen -p -N \"\" -f plik".into(),
        ));
    }
    SignKey::from_openssh(text)
        .map_err(|_| Error::BadKey(format!("nieobsługiwany typ {}", key.algorithm())))
}

/// Stan zestawiania sesji.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Handshake,
    /// Zalogowano, trzeba otworzyć kanał.
    OpenChannel,
    /// Kanał otwarty, czekamy na `SessionOpened`.
    Opening,
    Running,
}

/// Połączenie SSH z otwartą powłoką.
pub struct Client<S> {
    runner: Box<Runner<'static, sunset::Client>>,
    stream: S,
    opts: Options,
    phase: Phase,
    chan: Option<ChanHandle>,
    /// Bajty z gniazda jeszcze nieprzyjęte przez `runner.input`.
    inbuf: Vec<u8>,
    inpos: usize,
    eof: bool,
    exit: Option<u32>,
    closed: bool,
    host_key: Option<String>,
    password_used: bool,
    key_used: bool,
    /// Banner serwera i inne komunikaty do pokazania użytkownikowi.
    notices: Vec<String>,
    /// Dane z klawiatury czekające na okno kanału.
    pending: Vec<u8>,
    last_traffic: Instant,
}

impl<S: Read + Write> Client<S> {
    /// Loguje się i otwiera powłokę z pseudoterminalem. `stream` musi być
    /// nieblokujący.
    pub fn connect(stream: S, opts: Options) -> Result<Self> {
        let timeout = opts.timeout;
        let mut c = Client {
            runner: Box::new(Runner::new_client_owned()),
            stream,
            opts,
            phase: Phase::Handshake,
            chan: None,
            inbuf: vec![0; 4096],
            inpos: 0,
            eof: false,
            exit: None,
            closed: false,
            host_key: None,
            password_used: false,
            key_used: false,
            notices: Vec::new(),
            pending: Vec::new(),
            last_traffic: Instant::now(),
        };
        c.inbuf.clear();
        let deadline = Instant::now() + timeout;
        while c.phase != Phase::Running {
            if c.closed {
                return Err(Error::Closed(c.exit));
            }
            if Instant::now() > deadline {
                return Err(Error::Timeout);
            }
            match c.pump() {
                Ok(true) => {}
                Ok(false) => sleep(Duration::from_millis(2)),
                Err(Error::AuthFailed(_)) => return Err(Error::AuthFailed(c.auth_failure())),
                Err(e) => return Err(e),
            }
        }
        Ok(c)
    }

    /// Opis nieudanego logowania na podstawie tego, co serwer pozwolił wypróbować.
    fn auth_failure(&self) -> String {
        let user = &self.opts.user;
        if self.opts.key.is_some() {
            if self.key_used {
                format!(
                    "serwer nie przyjął klucza dla użytkownika „{user}” \
                     (czy klucz publiczny jest w ~/.ssh/authorized_keys?)"
                )
            } else {
                "serwer nie pozwala logować się kluczem".into()
            }
        } else if self.password_used {
            format!(
                "serwer odrzucił hasło użytkownika „{user}” (albo taki użytkownik nie istnieje)"
            )
        } else {
            "serwer nie pozwala logować się hasłem \
             (PasswordAuthentication no w sshd_config?); użyj klucza"
                .into()
        }
    }

    /// Odcisk klucza serwera (`SHA256:...`).
    pub fn host_key(&self) -> Option<&str> {
        self.host_key.as_deref()
    }

    /// Czy klucz serwera jest nowy (trzeba go zapamiętać).
    pub fn host_key_is_new(&self) -> bool {
        self.opts.known_host_key.is_none()
    }

    /// Komunikaty dla użytkownika (np. banner serwera).
    pub fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }

    /// Czyta dane z powłoki, czekając najwyżej `timeout`. `Ok(0)` = brak danych.
    pub fn read(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
        let deadline = Instant::now() + timeout;
        loop {
            let n = self.read_ready(buf)?;
            if n > 0 {
                return Ok(n);
            }
            if self.closed || self.eof {
                return Err(Error::Closed(self.exit));
            }
            let busy = self.pump()?;
            if self.read_ready_len() > 0 {
                continue;
            }
            if Instant::now() >= deadline {
                return Ok(0);
            }
            if !busy {
                sleep(Duration::from_millis(1));
            }
        }
    }

    /// Wysyła dane do powłoki (kolejkuje to, co nie mieści się w oknie kanału).
    pub fn write_all(&mut self, data: &[u8]) -> Result<()> {
        if self.closed {
            return Err(Error::Closed(self.exit));
        }
        self.pending.extend_from_slice(data);
        self.flush_pending()?;
        self.pump()?;
        Ok(())
    }

    /// Zgłasza nowy rozmiar ekranu.
    pub fn resize(&mut self, cols: u32, rows: u32) -> Result<()> {
        self.opts.cols = cols;
        self.opts.rows = rows;
        self.send_winch()
    }

    /// Podtrzymanie połączenia: jeśli przez `idle` nic nie szło w żadną
    /// stronę, wysyła zgłoszenie rozmiaru okna (ten sam rozmiar, więc powłoka
    /// nie dostaje SIGWINCH), żeby NAT i zapory nie zapomniały połączenia.
    pub fn keepalive(&mut self, idle: Duration) -> Result<()> {
        if self.phase == Phase::Running && self.last_traffic.elapsed() >= idle {
            self.send_winch()?;
            self.last_traffic = Instant::now();
        }
        Ok(())
    }

    /// Zwraca gniazdo (np. żeby je zamknąć).
    pub fn stream(&self) -> &S {
        &self.stream
    }

    fn send_winch(&mut self) -> Result<()> {
        if let Some(chan) = &self.chan {
            let w = sunset::packets::WinChange {
                cols: self.opts.cols,
                rows: self.opts.rows,
                width: 0,
                height: 0,
            };
            self.runner.term_window_change(chan, &w)?;
            self.pump()?;
        }
        Ok(())
    }

    fn read_ready_len(&self) -> usize {
        match (&self.chan, self.runner.read_channel_ready()) {
            (Some(ch), Some((num, _, len))) if num == ch.num() => len,
            _ => 0,
        }
    }

    fn read_ready(&mut self, buf: &mut [u8]) -> Result<usize> {
        let Some(chan) = &self.chan else { return Ok(0) };
        match self.runner.read_channel_ready() {
            Some((num, _, _)) if num == chan.num() => {
                // Zwykłe dane i stderr idą na ten sam ekran.
                let (n, _) = self.runner.read_channel_either(chan, buf)?;
                Ok(n)
            }
            Some(_) => {
                // Dane dla nieznanego kanału: nie blokuj kolejki.
                Ok(0)
            }
            None => {
                if self.runner.is_channel_eof(chan) {
                    self.eof = true;
                }
                Ok(0)
            }
        }
    }

    fn flush_pending(&mut self) -> Result<()> {
        let Some(chan) = &self.chan else {
            return Ok(());
        };
        while !self.pending.is_empty() {
            let room = match self.runner.write_channel_ready(chan, ChanData::Normal)? {
                None => return Err(Error::Closed(self.exit)),
                Some(0) => break,
                Some(n) => n,
            };
            let n = room.min(self.pending.len());
            let n = self
                .runner
                .write_channel(chan, ChanData::Normal, &self.pending[..n])?;
            if n == 0 {
                break;
            }
            self.pending.drain(..n);
            self.last_traffic = Instant::now();
        }
        Ok(())
    }

    /// Jeden obrót pętli: wyślij, przetwórz zdarzenia, odbierz.
    /// Zwraca `true`, jeśli cokolwiek się wydarzyło.
    fn pump(&mut self) -> Result<bool> {
        let mut busy = false;

        // Wyjście do gniazda.
        loop {
            let out = self.runner.output_buf();
            if out.is_empty() {
                break;
            }
            match self.stream.write(out) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(n) => {
                    self.runner.consume_output(n);
                    self.last_traffic = Instant::now();
                    busy = true;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }

        // Zdarzenia protokołu.
        for _ in 0..32 {
            if !self.handle_event()? {
                break;
            }
            busy = true;
        }

        if self.phase == Phase::OpenChannel {
            self.chan = Some(self.runner.open_client_session()?);
            self.phase = Phase::Opening;
            busy = true;
        }
        if self.phase == Phase::Running && !self.pending.is_empty() {
            self.flush_pending()?;
        }

        // Wejście z gniazda.
        if self.inbuf.len() == self.inpos && !self.closed {
            self.inbuf.resize(4096, 0);
            self.inpos = 0;
            match self.stream.read(&mut self.inbuf) {
                Ok(0) => {
                    self.inbuf.clear();
                    self.runner.close_input();
                    self.closed = true;
                    busy = true;
                }
                Ok(n) => {
                    self.inbuf.truncate(n);
                    busy = true;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    self.inbuf.clear();
                }
                Err(e) => return Err(e.into()),
            }
        }
        while self.inpos < self.inbuf.len() && self.runner.is_input_ready() {
            let n = self.runner.input(&self.inbuf[self.inpos..])?;
            if n == 0 {
                break;
            }
            self.inpos += n;
            self.last_traffic = Instant::now();
            busy = true;
        }
        Ok(busy)
    }

    /// Obsługuje jedno zdarzenie z `runner.progress()`. `false` = brak zdarzeń.
    fn handle_event(&mut self) -> Result<bool> {
        let ev = match self.runner.progress() {
            Ok(ev) => ev,
            Err(sunset::Error::NoRoom { .. }) => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let Event::Cli(ev) = ev else { return Ok(false) };
        match ev {
            CliEvent::Hostkey(h) => {
                let got = h.hostkey()?.fingerprint()?.to_string();
                match &self.opts.known_host_key {
                    Some(expected) if *expected != got => {
                        // Bez h.reject(): połączenie i tak jest porzucane.
                        let expected = expected.clone();
                        return Err(Error::HostKeyChanged { expected, got });
                    }
                    _ => {
                        h.accept()?;
                        self.host_key = Some(got);
                    }
                }
            }
            CliEvent::Banner(b) => {
                if let Ok(text) = b.banner() {
                    let text = text.trim_end();
                    if !text.is_empty() {
                        self.notices.push(text.to_string());
                    }
                }
            }
            CliEvent::Username(r) => r.username(&self.opts.user)?,
            CliEvent::Pubkey(r) => match (&self.opts.key, self.key_used) {
                (Some(k), false) => {
                    self.key_used = true;
                    r.pubkey(k.clone())?
                }
                _ => r.skip()?,
            },
            CliEvent::Password(r) => match (&self.opts.password, self.password_used) {
                (Some(p), false) => {
                    self.password_used = true;
                    // Tylko długość: pomaga wykryć problem z klawiaturą, nie zdradza hasła.
                    log::info!(
                        "SSH: wysyłam hasło użytkownika {} ({} znaków)",
                        self.opts.user,
                        p.chars().count()
                    );
                    r.password(p)?
                }
                _ => r.skip()?,
            },
            CliEvent::AgentSign(r) => r.skip()?,
            CliEvent::Authenticated => {
                log::info!("SSH: zalogowano jako {}", self.opts.user);
                self.phase = Phase::OpenChannel;
            }
            CliEvent::SessionOpened(mut s) => {
                let mut term = heapless_term(&self.opts.term);
                if term.is_empty() {
                    term = heapless_term("xterm");
                }
                s.pty(Pty {
                    term,
                    cols: self.opts.cols,
                    rows: self.opts.rows,
                    width: 0,
                    height: 0,
                    modes: Default::default(),
                })?;
                s.shell()?;
                self.phase = Phase::Running;
            }
            CliEvent::SessionExit(e) => {
                if let sunset::CliSessionExit::Status(code) = e {
                    self.exit = Some(code);
                }
            }
            CliEvent::Defunct => {
                self.closed = true;
                return Ok(false);
            }
            CliEvent::PollAgain => {}
        }
        Ok(true)
    }
}

fn heapless_term(s: &str) -> heapless::String<{ sunset::config::MAX_TERM }> {
    let mut t = heapless::String::new();
    for ch in s.chars().take(sunset::config::MAX_TERM) {
        if t.push(ch).is_err() {
            break;
        }
    }
    t
}
