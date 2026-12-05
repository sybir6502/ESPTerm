//! Przechowywanie konfiguracji i sesji w plikach (karta SD).

use crate::config::Config;
use crate::model::{Session, ValidationError};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    /// Plik istnieje, ale ma błędy składni lub nieznane wartości.
    Parse {
        file: String,
        message: String,
    },
    Serialize(String),
    Invalid(Vec<ValidationError>),
    /// Identyfikator sesji zawiera niedozwolone znaki.
    BadId(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "błąd karty SD: {e}"),
            StoreError::Parse { file, message } => write!(f, "{file}: {message}"),
            StoreError::Serialize(m) => write!(f, "nie udało się zapisać: {m}"),
            StoreError::Invalid(errs) => {
                write!(f, "niepoprawna sesja:")?;
                for e in errs {
                    write!(f, " {e};")?;
                }
                Ok(())
            }
            StoreError::BadId(id) => write!(f, "niepoprawny identyfikator sesji: {id}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// Wpis listy sesji: identyfikator (nazwa pliku) i sesja albo błąd odczytu.
pub type SessionEntry = (String, Result<Session, StoreError>);

/// Dostęp do katalogu z konfiguracją na karcie SD.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
}

const SESSIONS: &str = "sessions";
const KEYS: &str = "keys";
const CONFIG: &str = "config.toml";
const MAX_ID_LEN: usize = 32;

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Store { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Tworzy strukturę katalogów, jeśli jej nie ma (np. pusta karta).
    pub fn init(&self) -> Result<(), StoreError> {
        fs::create_dir_all(self.root.join(SESSIONS))?;
        fs::create_dir_all(self.root.join(KEYS))?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<Config, StoreError> {
        let path = self.root.join(CONFIG);
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| StoreError::Parse {
                file: CONFIG.into(),
                message: e.to_string(),
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_config(&self, config: &Config) -> Result<(), StoreError> {
        let text =
            toml::to_string_pretty(config).map_err(|e| StoreError::Serialize(e.to_string()))?;
        write_atomic(&self.root.join(CONFIG), text.as_bytes())
    }

    /// Wszystkie sesje posortowane po nazwie. Uszkodzony plik nie blokuje
    /// pozostałych: jego błąd trafia na listę, żeby pokazać go w menu.
    pub fn list_sessions(&self) -> Result<Vec<SessionEntry>, StoreError> {
        let dir = self.root.join(SESSIONS);
        let mut out = Vec::new();
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let path = entry?.path();
            // FAT bywa niewrażliwy na wielkość liter, więc rozszerzenie też.
            let is_toml = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_toml || id.starts_with('.') {
                continue;
            }
            let id = id.to_string();
            let session = self.load_session(&id);
            out.push((id, session));
        }
        // Po nazwie, a przy równych nazwach po identyfikatorze, żeby kolejność
        // nie zależała od kolejności plików w katalogu.
        out.sort_by_cached_key(|(id, s)| {
            let name = match s {
                Ok(s) => s.name.to_lowercase(),
                Err(_) => id.clone(),
            };
            (name, id.clone())
        });
        Ok(out)
    }

    pub fn load_session(&self, id: &str) -> Result<Session, StoreError> {
        check_id(id)?;
        let text = fs::read_to_string(self.session_path(id))?;
        Session::from_toml(&text).map_err(|e| StoreError::Parse {
            file: format!("{SESSIONS}/{id}.toml"),
            message: e.to_string(),
        })
    }

    /// Zapisuje sesję po walidacji. `id = None` tworzy nowy plik z nazwą
    /// wyprowadzoną z nazwy sesji. Zwraca identyfikator.
    pub fn save_session(&self, id: Option<&str>, session: &Session) -> Result<String, StoreError> {
        let errs = session.validate();
        if !errs.is_empty() {
            return Err(StoreError::Invalid(errs));
        }
        let id = match id {
            Some(id) => {
                check_id(id)?;
                id.to_string()
            }
            None => self.unique_id(&slugify(&session.name)),
        };
        let text = session
            .to_toml()
            .map_err(|e| StoreError::Serialize(e.to_string()))?;
        fs::create_dir_all(self.root.join(SESSIONS))?;
        write_atomic(&self.session_path(&id), text.as_bytes())?;
        Ok(id)
    }

    pub fn delete_session(&self, id: &str) -> Result<(), StoreError> {
        check_id(id)?;
        fs::remove_file(self.session_path(id))?;
        Ok(())
    }

    /// Ścieżka do pliku klucza SSH z katalogu `keys/`.
    pub fn key_path(&self, file: &str) -> Result<PathBuf, StoreError> {
        check_id_chars(file)
            .then(|| self.root.join(KEYS).join(file))
            .ok_or_else(|| StoreError::BadId(file.into()))
    }

    fn session_path(&self, id: &str) -> PathBuf {
        self.root.join(SESSIONS).join(format!("{id}.toml"))
    }

    fn unique_id(&self, base: &str) -> String {
        let mut id = base.to_string();
        let mut n = 2;
        while self.session_path(&id).exists() {
            let suffix = format!("-{n}");
            let cut = base.len().min(MAX_ID_LEN - suffix.len());
            id = format!("{}{suffix}", &base[..cut]);
            n += 1;
        }
        id
    }
}

fn check_id_chars(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn check_id(id: &str) -> Result<(), StoreError> {
    if check_id_chars(id) {
        Ok(())
    } else {
        Err(StoreError::BadId(id.into()))
    }
}

/// Zapis przez plik tymczasowy, żeby zanik zasilania w trakcie zapisu nie
/// zostawił uciętego pliku. FAT nie nadpisuje pliku przy `rename`, więc
/// stary plik trzeba najpierw usunąć.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), StoreError> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Nazwa sesji na bezpieczną nazwę pliku: małe litery ASCII, cyfry i `-`.
/// Polskie znaki są zamieniane na litery bez ogonków.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c == '-' && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push(c);
        if out.len() >= MAX_ID_LEN - 3 {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "sesja".into()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SerialSettings, Transport};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn temp_store() -> Store {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vga32term-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        let s = Store::new(dir);
        s.init().unwrap();
        s
    }

    fn serial(name: &str) -> Session {
        Session {
            name: name.into(),
            terminal: Default::default(),
            transport: Transport::Serial(SerialSettings::default()),
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slugify("Zażółć gęślą jaźń!"), "zazolc-gesla-jazn");
        assert_eq!(slugify("  --  "), "sesja");
        assert_eq!(slugify("Router #1 (Cisco)"), "router-1-cisco");
        assert!(slugify(&"x".repeat(100)).len() < MAX_ID_LEN);
    }

    #[test]
    fn save_list_load_delete() {
        let st = temp_store();
        let id1 = st.save_session(None, &serial("Zebra")).unwrap();
        let id2 = st.save_session(None, &serial("Antena")).unwrap();
        let id3 = st.save_session(None, &serial("Zebra")).unwrap();
        assert_eq!((id1.as_str(), id3.as_str()), ("zebra", "zebra-2"));

        // Uszkodzony plik pojawia się na liście jako błąd.
        fs::write(st.root().join("sessions/zepsuta.toml"), "name = ").unwrap();

        let list = st.list_sessions().unwrap();
        let ids: Vec<_> = list.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, [id2.as_str(), "zebra", "zebra-2", "zepsuta"]);
        assert!(matches!(list[3].1, Err(StoreError::Parse { .. })));

        let mut s = st.load_session("zebra").unwrap();
        s.name = "Zebra 2".into();
        st.save_session(Some("zebra"), &s).unwrap();
        assert_eq!(st.load_session("zebra").unwrap().name, "Zebra 2");

        st.delete_session("zebra").unwrap();
        assert!(st.load_session("zebra").is_err());
        fs::remove_dir_all(st.root()).unwrap();
    }

    #[test]
    fn rejects_invalid_and_path_traversal() {
        let st = temp_store();
        assert!(matches!(
            st.save_session(None, &serial("")),
            Err(StoreError::Invalid(_))
        ));
        assert!(matches!(
            st.load_session("../config"),
            Err(StoreError::BadId(_))
        ));
        assert!(st.key_path("../../etc/passwd").is_err());
        assert!(st.key_path("id_ed25519").is_ok());
        fs::remove_dir_all(st.root()).unwrap();
    }

    #[test]
    fn config_defaults_when_missing() {
        let st = temp_store();
        assert_eq!(st.load_config().unwrap(), Config::default());
        let c = Config {
            autostart: Some("router".into()),
            ..Config::default()
        };
        st.save_config(&c).unwrap();
        assert_eq!(st.load_config().unwrap(), c);
        fs::remove_dir_all(st.root()).unwrap();
    }
}
