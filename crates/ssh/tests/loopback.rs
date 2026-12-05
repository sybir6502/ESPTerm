//! Klient przeciw serwerowi SSH z tej samej biblioteki (sunset) na localhost.
//! Serwer odsyła każdy odebrany bajt jako `<bajt>`, żeby echo było widać.

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use ssh::{Client, Error, Options};
use sunset::{ChanData, ChanHandle, Event, KeyType, Runner, ServEvent, SignKey};

const PASSWORD: &str = "tajne";

struct ServerCfg {
    host_key: SignKey,
    allowed_pubkey: Option<SignKey>,
}

/// Jedno połączenie obsłużone w osobnym wątku. Zwraca port.
fn spawn_server(cfg: ServerCfg) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        s.set_nonblocking(true).unwrap();
        let mut r = Box::new(Runner::<sunset::Server>::new_server_owned());
        let mut chan: Option<ChanHandle> = None;
        let mut inbuf = Vec::new();
        let mut inpos = 0;
        let mut echo = Vec::<u8>::new();
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            // wyjście
            loop {
                let out = r.output_buf();
                if out.is_empty() {
                    break;
                }
                match s.write(out) {
                    Ok(n) => r.consume_output(n),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(_) => return,
                }
            }
            // zdarzenia
            loop {
                let ev = match r.progress() {
                    Ok(ev) => ev,
                    Err(_) => return,
                };
                let Event::Serv(ev) = ev else { break };
                match ev {
                    ServEvent::Hostkeys(h) => h.hostkeys(&[&cfg.host_key]).unwrap(),
                    ServEvent::FirstAuth(mut a) => {
                        a.enable_password_auth(true).unwrap();
                        a.enable_pubkey_auth(true).unwrap();
                        a.reject().unwrap();
                    }
                    ServEvent::PasswordAuth(a) => {
                        if a.password().unwrap() == PASSWORD && a.username().unwrap() == "jan" {
                            a.allow().unwrap()
                        } else {
                            a.reject().unwrap()
                        }
                    }
                    ServEvent::PubkeyAuth(a) => {
                        let ok = cfg
                            .allowed_pubkey
                            .as_ref()
                            .is_some_and(|k| k.pubkey() == a.pubkey().unwrap());
                        if ok {
                            a.allow().unwrap()
                        } else {
                            a.reject().unwrap()
                        }
                    }
                    ServEvent::OpenSession(o) => chan = Some(o.accept().unwrap()),
                    ServEvent::SessionPty(p) => p.succeed().unwrap(),
                    ServEvent::SessionShell(p) => p.succeed().unwrap(),
                    ServEvent::SessionEnv(p) => p.succeed().unwrap(),
                    ServEvent::Defunct => return,
                    ServEvent::PollAgain | ServEvent::Authenticated => {}
                    _ => break,
                }
            }
            // echo
            if let Some(ch) = &chan {
                let mut buf = [0u8; 256];
                if let Ok((n, _)) = r.read_channel_either(ch, &mut buf) {
                    for &b in &buf[..n] {
                        echo.extend_from_slice(&[b'<', b, b'>']);
                    }
                }
                if !echo.is_empty() {
                    if let Ok(Some(room)) = r.write_channel_ready(ch, ChanData::Normal) {
                        let n = room.min(echo.len());
                        if let Ok(n) = r.write_channel(ch, ChanData::Normal, &echo[..n]) {
                            echo.drain(..n);
                        }
                    }
                }
            }
            // wejście
            if inpos == inbuf.len() {
                inbuf.resize(4096, 0);
                inpos = 0;
                match s.read(&mut inbuf) {
                    Ok(0) => return,
                    Ok(n) => inbuf.truncate(n),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => inbuf.clear(),
                    Err(_) => return,
                }
            }
            while inpos < inbuf.len() && r.is_input_ready() {
                match r.input(&inbuf[inpos..]) {
                    Ok(0) => break,
                    Ok(n) => inpos += n,
                    Err(_) => return,
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
    });
    port
}

fn host_key() -> SignKey {
    SignKey::generate(KeyType::Ed25519, None).unwrap()
}

fn options() -> Options {
    Options {
        user: "jan".into(),
        term: "xterm-256color".into(),
        cols: 80,
        rows: 30,
        password: Some(PASSWORD.into()),
        key: None,
        known_host_key: None,
        timeout: Duration::from_secs(10),
    }
}

fn connect(port: u16, opts: Options) -> Result<Client<TcpStream>, Error> {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_nonblocking(true).unwrap();
    Client::connect(s, opts)
}

fn read_until(c: &mut Client<TcpStream>, want: &[u8]) -> Vec<u8> {
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(5);
    while !got.windows(want.len()).any(|w| w == want) {
        assert!(Instant::now() < end, "brak {:?}, jest {:?}", want, got);
        let mut buf = [0u8; 64];
        let n = c.read(&mut buf, Duration::from_millis(50)).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    got
}

#[test]
fn password_login_and_echo() {
    let hk = host_key();
    let port = spawn_server(ServerCfg {
        host_key: hk.clone(),
        allowed_pubkey: None,
    });
    let mut c = connect(port, options()).unwrap();
    assert!(c.host_key_is_new());
    let fp = c.host_key().unwrap().to_string();
    assert!(fp.starts_with("SHA256:"), "{fp}");
    assert_eq!(fp, hk.pubkey().fingerprint().unwrap().to_string());

    c.write_all(b"ls\r").unwrap();
    read_until(&mut c, b"<l><s><\r>");
    // duża porcja danych (kilka okien kanału)
    let big: Vec<u8> = (0..5000).map(|i| b'a' + (i % 26) as u8).collect();
    c.write_all(&big).unwrap();
    read_until(&mut c, b"<y><z><a><b>");
    c.keepalive(Duration::ZERO).unwrap();
}

#[test]
fn wrong_password_is_rejected() {
    let port = spawn_server(ServerCfg {
        host_key: host_key(),
        allowed_pubkey: None,
    });
    let mut o = options();
    o.password = Some("zle".into());
    match connect(port, o) {
        Err(Error::AuthFailed(why)) => {
            assert!(why.contains("odrzucił hasło użytkownika „jan”"), "{why}")
        }
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("zalogowano złym hasłem"),
    }
}

#[test]
fn key_not_in_authorized_keys() {
    let port = spawn_server(ServerCfg {
        host_key: host_key(),
        allowed_pubkey: None,
    });
    let mut o = options();
    o.password = None;
    o.key = Some(SignKey::generate(KeyType::Ed25519, None).unwrap());
    match connect(port, o) {
        Err(Error::AuthFailed(why)) => assert!(why.contains("authorized_keys"), "{why}"),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("zalogowano nieznanym kluczem"),
    }
}

#[test]
fn changed_host_key_is_refused() {
    let port = spawn_server(ServerCfg {
        host_key: host_key(),
        allowed_pubkey: None,
    });
    let mut o = options();
    o.known_host_key = Some("SHA256:inny".into());
    match connect(port, o) {
        Err(Error::HostKeyChanged { expected, got }) => {
            assert_eq!(expected, "SHA256:inny");
            assert!(got.starts_with("SHA256:"));
        }
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("połączono mimo innego klucza"),
    }
}

#[test]
fn known_host_key_is_accepted() {
    let hk = host_key();
    let fp = hk.pubkey().fingerprint().unwrap().to_string();
    let port = spawn_server(ServerCfg {
        host_key: hk,
        allowed_pubkey: None,
    });
    let mut o = options();
    o.known_host_key = Some(fp);
    let c = connect(port, o).unwrap();
    assert!(!c.host_key_is_new());
}

#[test]
fn key_login_from_openssh_file() {
    let seed = [7u8; 32];
    let pair = ssh_key::private::Ed25519Keypair::from_seed(&seed);
    let text = ssh_key::PrivateKey::from(pair)
        .to_openssh(ssh_key::LineEnding::LF)
        .unwrap();
    let key = ssh::load_key(text.as_bytes()).unwrap();

    let port = spawn_server(ServerCfg {
        host_key: host_key(),
        allowed_pubkey: Some(key.clone()),
    });
    let mut o = options();
    o.password = None;
    o.key = Some(key);
    let mut c = connect(port, o).unwrap();
    c.write_all(b"x").unwrap();
    read_until(&mut c, b"<x>");
}

#[test]
fn bad_key_files() {
    assert!(matches!(ssh::load_key(b"smieci"), Err(Error::BadKey(_))));
    let pem = b"-----BEGIN RSA PRIVATE KEY-----\nAAAA\n-----END RSA PRIVATE KEY-----\n";
    match ssh::load_key(pem) {
        Err(Error::BadKey(m)) => assert!(m.contains("PEM"), "{m}"),
        _ => panic!(),
    }
}
