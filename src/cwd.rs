//! Averigua en qué carpeta está la shell de una pestaña.

use std::path::PathBuf;

/// PowerShell no cambia la carpeta de su proceso al hacer `cd`. Esto la actualiza cada vez
/// que muestra el prompt, sin cambiar el prompt del usuario. No debe llevar comillas dobles.
#[cfg(windows)]
pub const POWERSHELL_INIT: &str = "$global:NovaTermPrompt = $function:prompt; \
    function global:prompt { & $global:NovaTermPrompt; \
    try { [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath } catch {} }";

/// Carpeta actual del proceso `pid`, si se puede leer y todavía existe.
pub fn of_process(pid: u32) -> Option<PathBuf> {
    read(pid).filter(|p| p.is_dir())
}

#[cfg(not(windows))]
fn read(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// Windows no tiene una función para esto: se lee de la memoria del proceso
/// (PEB -> ProcessParameters -> CurrentDirectory).
#[cfg(all(windows, target_pointer_width = "64"))]
fn read(pid: u32) -> Option<PathBuf> {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;

    type Handle = *mut c_void;

    const PROCESS_VM_READ: u32 = 0x0010;
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    /// Posición de ProcessParameters dentro del PEB (64 bits).
    const PEB_PARAMS: usize = 0x20;
    /// Posición de CurrentDirectory.DosPath dentro de ProcessParameters (64 bits).
    const PARAMS_CWD: usize = 0x38;

    /// PROCESS_BASIC_INFORMATION; solo interesa la dirección del PEB.
    #[repr(C)]
    #[derive(Default)]
    struct BasicInfo {
        exit_status: usize,
        peb: usize,
        rest: [usize; 4],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(handle: Handle) -> i32;
        fn ReadProcessMemory(process: Handle, addr: *const c_void, buf: *mut c_void, len: usize, read: *mut usize) -> i32;
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(process: Handle, class: i32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    }

    struct Process(Handle);

    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    impl Process {
        /// Llena `buf` con la memoria del proceso a partir de `addr`.
        fn read<T: Copy>(&self, addr: usize, buf: &mut [T]) -> Option<()> {
            let len = size_of_val(buf);
            let mut done = 0;
            // SAFETY: `buf` tiene `len` bytes y solo se usa con enteros, válidos con cualquier valor.
            let ok = unsafe { ReadProcessMemory(self.0, addr as *const c_void, buf.as_mut_ptr().cast(), len, &mut done) };
            (ok != 0 && done == len).then_some(())
        }
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let process = Process(handle);

    let mut info = BasicInfo::default();
    // SAFETY: `info` tiene el tamaño que se indica. La clase 0 es ProcessBasicInformation.
    let status = unsafe {
        NtQueryInformationProcess(handle, 0, (&raw mut info).cast(), size_of::<BasicInfo>() as u32, std::ptr::null_mut())
    };
    if status < 0 || info.peb == 0 {
        return None;
    }

    let mut params = [0usize; 1];
    process.read(info.peb + PEB_PARAMS, &mut params)?;
    // UNICODE_STRING: longitud en bytes (16 bits), capacidad, relleno y puntero al texto.
    let mut len = [0u16; 1];
    process.read(params[0] + PARAMS_CWD, &mut len)?;
    let mut text = [0usize; 1];
    process.read(params[0] + PARAMS_CWD + 8, &mut text)?;
    let mut path = vec![0u16; len[0] as usize / 2];
    process.read(text[0], &mut path)?;
    Some(OsString::from_wide(&path).into())
}

#[cfg(all(windows, not(target_pointer_width = "64")))]
fn read(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_own_dir() {
        let expected = std::env::current_dir().unwrap().canonicalize().unwrap();
        let got = super::of_process(std::process::id()).unwrap().canonicalize().unwrap();
        assert_eq!(got, expected);
    }

    /// Comprueba que un `cd` en PowerShell se vea desde fuera.
    #[cfg(windows)]
    #[test]
    fn follows_powershell_cd() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        let target = std::env::temp_dir().canonicalize().unwrap();
        let script = format!("{}; Set-Location -LiteralPath $env:NOVATERM_TEST; prompt; Start-Sleep 60", super::POWERSHELL_INIT);
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .env("NOVATERM_TEST", std::env::temp_dir())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let mut found = false;
        while !found && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(100));
            found = super::of_process(child.id()).and_then(|p| p.canonicalize().ok()) == Some(target.clone());
        }
        let _ = child.kill();
        let _ = child.wait();
        assert!(found);
    }
}
