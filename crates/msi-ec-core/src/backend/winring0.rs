use crate::backend::IoPortTransport;
use crate::error::{MsiError, Result};

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    // Codici IOCTL identici a YAMDCC.ECAccess/EC.cs
    const IOCTL_READ_IO_PORT_BYTE: u32 = (40000 << 16) | (0x833 << 2) | (1 << 14);
    const IOCTL_WRITE_IO_PORT_BYTE: u32 = (40000 << 16) | (0x836 << 2) | (2 << 14);

    #[repr(C, packed)]
    struct WriteIoPortInput {
        port: u32,
        value: u8,
    }

    pub struct WinRing0Transport {
        handle: HANDLE,
    }

    unsafe impl Send for WinRing0Transport {}
    unsafe impl Sync for WinRing0Transport {}

    impl WinRing0Transport {
        pub fn open() -> Result<Self> {
            let handle = unsafe {
                CreateFileW(
                    w!(r"\\.\WinRing0_1_2_0"),
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                )
            }
            .map_err(|e| {
                MsiError::Driver(format!(
                    "Impossibile aprire \\\\.\\WinRing0_1_2_0 (driver non caricato o permessi admin richiesti): {e}"
                ))
            })?;

            if handle.is_invalid() {
                return Err(MsiError::Driver("Handle WinRing0_1_2_0 non valido".into()));
            }
            Ok(Self { handle })
        }
    }

    impl Drop for WinRing0Transport {
        fn drop(&mut self) {
            if !self.handle.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
            }
        }
    }

    impl IoPortTransport for WinRing0Transport {
        fn transport_name(&self) -> &'static str {
            "WinRing0_1_2_0"
        }

        fn read_port_u8(&self, port: u16) -> Result<u8> {
            let in_port: u32 = port as u32;
            let mut out_val: u32 = 0;
            let mut bytes_returned: u32 = 0;

            unsafe {
                DeviceIoControl(
                    self.handle,
                    IOCTL_READ_IO_PORT_BYTE,
                    Some(&in_port as *const u32 as *const c_void),
                    std::mem::size_of::<u32>() as u32,
                    Some(&mut out_val as *mut u32 as *mut c_void),
                    std::mem::size_of::<u32>() as u32,
                    Some(&mut bytes_returned),
                    None,
                )
            }
            .map_err(|e| MsiError::Driver(format!("WinRing0 ReadIOPortByte({port:#04X}): {e}")))?;

            Ok((out_val & 0xFF) as u8)
        }

        fn write_port_u8(&self, port: u16, val: u8) -> Result<()> {
            let input = WriteIoPortInput {
                port: port as u32,
                value: val,
            };
            let mut bytes_returned: u32 = 0;

            unsafe {
                DeviceIoControl(
                    self.handle,
                    IOCTL_WRITE_IO_PORT_BYTE,
                    Some(&input as *const WriteIoPortInput as *const c_void),
                    std::mem::size_of::<WriteIoPortInput>() as u32,
                    None,
                    0,
                    Some(&mut bytes_returned),
                    None,
                )
            }
            .map_err(|e| {
                MsiError::Driver(format!(
                    "WinRing0 WriteIOPortByte({port:#04X}, {val:#04X}): {e}"
                ))
            })?;

            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub struct WinRing0Transport;
    impl WinRing0Transport {
        pub fn open() -> Result<Self> {
            Err(MsiError::Unsupported {
                backend: "WinRing0".into(),
                detail: "Solo Windows".into(),
            })
        }
    }
    impl IoPortTransport for WinRing0Transport {
        fn transport_name(&self) -> &'static str {
            "WinRing0"
        }
        fn read_port_u8(&self, _port: u16) -> Result<u8> {
            unreachable!()
        }
        fn write_port_u8(&self, _port: u16, _val: u8) -> Result<()> {
            unreachable!()
        }
    }
}

pub use imp::WinRing0Transport;
