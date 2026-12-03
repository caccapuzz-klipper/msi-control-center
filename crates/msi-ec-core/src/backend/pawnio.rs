use crate::backend::IoPortTransport;
use crate::error::{MsiError, Result};

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::CString;
    use std::path::{Path, PathBuf};
    use windows::core::{s, PCSTR, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type FnPawnIoOpen = unsafe extern "system" fn(*mut HANDLE) -> i32;
    type FnPawnIoLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
    type FnPawnIoExecute =
        unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
    type FnPawnIoClose = unsafe extern "system" fn(HANDLE) -> i32;

    pub struct PawnIoTransport {
        module: HMODULE,
        handle: HANDLE,
        fn_execute: FnPawnIoExecute,
        fn_close: FnPawnIoClose,
    }

    unsafe impl Send for PawnIoTransport {}
    unsafe impl Sync for PawnIoTransport {}

    fn find_file(candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates.iter().find(|p| p.is_file()).cloned()
    }

    fn pawnio_dir() -> PathBuf {
        std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
            .join("PawnIO")
    }

    impl PawnIoTransport {
        pub fn open() -> Result<Self> {
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| PathBuf::from("."));
            let p_dir = pawnio_dir();

            let dll_path = find_file(&[
                exe_dir.join("PawnIOLib.dll"),
                p_dir.join("PawnIOLib.dll"),
            ])
            .ok_or_else(|| {
                MsiError::Driver(
                    "PawnIOLib.dll non trovata (installa PawnIO da pawnio.eu per accesso EC sicuro HVCI)".into(),
                )
            })?;

            let bin_path = find_file(&[
                exe_dir.join("LpcACPIEC.bin"),
                exe_dir.join("assets").join("LpcACPIEC.bin"),
                p_dir.join("modules").join("LpcACPIEC.bin"),
                p_dir.join("LpcACPIEC.bin"),
            ])
            .ok_or_else(|| {
                MsiError::Driver(
                    "Modulo LpcACPIEC.bin non trovato (necessario per PawnIO EC 0x62/0x66)".into(),
                )
            })?;

            let blob = std::fs::read(&bin_path)?;
            let wide: Vec<u16> = dll_path
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }
                .map_err(|e| MsiError::Driver(format!("LoadLibraryW(PawnIOLib.dll): {e}")))?;

            let load_sym = |name: PCSTR| -> Result<*const ()> {
                let addr = unsafe { GetProcAddress(module, name) }.ok_or_else(|| {
                    MsiError::Driver(format!("Simbolo PawnIOLib mancante: {:?}", name))
                })?;
                Ok(addr as *const ())
            };

            let fn_open: FnPawnIoOpen = unsafe { std::mem::transmute(load_sym(s!("pawnio_open"))?) };
            let fn_load: FnPawnIoLoad = unsafe { std::mem::transmute(load_sym(s!("pawnio_load"))?) };
            let fn_execute: FnPawnIoExecute =
                unsafe { std::mem::transmute(load_sym(s!("pawnio_execute"))?) };
            let fn_close: FnPawnIoClose =
                unsafe { std::mem::transmute(load_sym(s!("pawnio_close"))?) };

            let mut handle = HANDLE::default();
            let hr = unsafe { fn_open(&mut handle) };
            if hr < 0 || handle.is_invalid() {
                unsafe {
                    let _ = FreeLibrary(module);
                }
                return Err(MsiError::Driver(format!(
                    "pawnio_open fallito (HRESULT={hr:#010X})"
                )));
            }

            let hr = unsafe { fn_load(handle, blob.as_ptr(), blob.len()) };
            if hr < 0 {
                unsafe {
                    let _ = fn_close(handle);
                    let _ = CloseHandle(handle);
                    let _ = FreeLibrary(module);
                }
                return Err(MsiError::Driver(format!(
                    "pawnio_load(LpcACPIEC.bin) fallito (HRESULT={hr:#010X})"
                )));
            }

            Ok(Self {
                module,
                handle,
                fn_execute,
                fn_close,
            })
        }
    }

    impl Drop for PawnIoTransport {
        fn drop(&mut self) {
            unsafe {
                let _ = (self.fn_close)(self.handle);
                let _ = FreeLibrary(self.module);
            }
        }
    }

    impl IoPortTransport for PawnIoTransport {
        fn transport_name(&self) -> &'static str {
            "PawnIO (LpcACPIEC)"
        }

        fn read_port_u8(&self, port: u16) -> Result<u8> {
            let name = CString::new("ioctl_pio_read").unwrap();
            let inp = [port as u64];
            let mut out = [0u64; 1];
            let mut ret_size = 0usize;
            let hr = unsafe {
                (self.fn_execute)(
                    self.handle,
                    PCSTR(name.as_ptr() as *const u8),
                    inp.as_ptr(),
                    inp.len(),
                    out.as_mut_ptr(),
                    out.len(),
                    &mut ret_size,
                )
            };
            if hr < 0 {
                return Err(MsiError::Driver(format!(
                    "PawnIO ioctl_pio_read({port:#04X}) HRESULT={hr:#010X}"
                )));
            }
            Ok((out[0] & 0xFF) as u8)
        }

        fn write_port_u8(&self, port: u16, val: u8) -> Result<()> {
            let name = CString::new("ioctl_pio_write").unwrap();
            let inp = [port as u64, val as u64];
            let mut ret_size = 0usize;
            let hr = unsafe {
                (self.fn_execute)(
                    self.handle,
                    PCSTR(name.as_ptr() as *const u8),
                    inp.as_ptr(),
                    inp.len(),
                    std::ptr::null_mut(),
                    0,
                    &mut ret_size,
                )
            };
            if hr < 0 {
                return Err(MsiError::Driver(format!(
                    "PawnIO ioctl_pio_write({port:#04X}, {val:#04X}) HRESULT={hr:#010X}"
                )));
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct PawnIoTransport;
    impl PawnIoTransport {
        pub fn open() -> Result<Self> {
            Err(MsiError::Unsupported {
                backend: "PawnIO".into(),
                detail: "Solo Windows".into(),
            })
        }
    }
    impl IoPortTransport for PawnIoTransport {
        fn transport_name(&self) -> &'static str {
            "PawnIO"
        }
        fn read_port_u8(&self, _port: u16) -> Result<u8> {
            unreachable!()
        }
        fn write_port_u8(&self, _port: u16, _val: u8) -> Result<()> {
            unreachable!()
        }
    }
}

pub use imp::PawnIoTransport;
