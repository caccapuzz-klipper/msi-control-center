use thiserror::Error;

pub type Result<T> = std::result::Result<T, MsiError>;

#[derive(Debug, Error)]
pub enum MsiError {
    #[error("Errore I/O: {0}")]
    Io(#[from] std::io::Error),

    #[error("Errore accesso driver/hardware: {0}")]
    Driver(String),

    #[error("Timeout comunicazione EC sulla porta {port:#04X}: {reason}")]
    EcTimeout { port: u16, reason: String },

    #[error("Impossibile acquisire il mutex EC (Global\\Access_EC): {0}")]
    Mutex(String),

    #[error("Operazione non supportata dal backend '{backend}': {detail}")]
    Unsupported { backend: String, detail: String },

    #[error("Modalità sola lettura attiva: scrittura EC bloccata")]
    ReadOnlyMode,

    #[error("Validazione curva ventole fallita: {0}")]
    InvalidCurve(String),

    #[error("Configurazione non valida: {0}")]
    Config(String),

    #[error("Errore parsing XML YAMDCC: {0}")]
    Xml(String),

    #[error("Errore WMI/Win32: {0}")]
    Win32(String),

    #[error("Dispositivo HID RGB non trovato o non accessibile: {0}")]
    Hid(String),
}
