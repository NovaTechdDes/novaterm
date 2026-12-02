//! Actualizaciones automáticas desde GitHub Releases.
//!
//! - Un hilo en segundo plano revisa cada tanto si hay un release con una versión mayor que la
//!   de `Cargo.toml`. Si lo hay, avisa a la ventana, que muestra el botón "Actualizar".
//! - Al apretarlo se descarga el release y se instala:
//!     - Windows instalado con el .msi: se ejecuta el .msi nuevo y se vuelve a abrir NovaTerm.
//!     - Windows portable (.zip) y Linux (.tar.gz): se reemplaza el ejecutable y se reinicia.
//!
//! Para no agrandar el binario se usan programas que ya trae el sistema: `curl` para descargar y
//! `tar` para descomprimir (los dos vienen con Windows 10 y con casi cualquier Linux).
//!
//! Se puede desactivar la búsqueda definiendo la variable de entorno `NOVATERM_NO_UPDATE`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use winit::event_loop::EventLoopProxy;

use crate::session::UserEvent;

const REPO: &str = "NovaTechdDes/novaterm";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Estado de la actualización, tal como lo ve la ventana.
#[derive(Clone, PartialEq)]
pub enum Status {
    /// No se conoce ninguna versión nueva.
    Idle,
    /// Hay una versión nueva (el tag, por ejemplo "v0.3.0").
    Available(String),
    /// Descargando e instalando esa versión.
    Installing(String),
    /// Falló la instalación; se puede reintentar.
    Failed(String),
}

impl Status {
    /// Texto del botón de la barra de pestañas (None = no se muestra).
    pub fn label(&self) -> Option<String> {
        match self {
            Status::Idle => None,
            Status::Available(tag) => Some(format!("↑ Actualizar a {tag}")),
            Status::Installing(_) => Some("↓ Actualizando…".into()),
            Status::Failed(_) => Some("↻ Reintentar actualización".into()),
        }
    }
}

/// Mensajes de los hilos de actualización a la ventana.
pub enum Msg {
    Available(String),
    Failed(String, String),
    /// La versión nueva ya se está abriendo: hay que cerrar esta.
    Restart,
}

/// Borra el ejecutable viejo que deja una actualización portable.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(old_path(&exe));
    }
}

/// Revisa al arrancar y luego cada unas horas, hasta encontrar una versión nueva.
pub fn start_checker(proxy: EventLoopProxy<UserEvent>) {
    if std::env::var_os("NOVATERM_NO_UPDATE").is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("update-check".into()).spawn(move || {
        loop {
            match latest_tag() {
                Ok(tag) if is_newer(&tag) => {
                    let _ = proxy.send_event(UserEvent::Update(Msg::Available(tag)));
                    return;
                }
                Ok(_) => {}
                Err(e) => eprintln!("No se pudo buscar actualizaciones: {e}"),
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// Descarga e instala `tag` en segundo plano.
pub fn start_install(tag: String, proxy: EventLoopProxy<UserEvent>) {
    let _ = std::thread::Builder::new().name("update-install".into()).spawn(move || {
        let msg = match install(&tag) {
            Ok(()) => Msg::Restart,
            Err(e) => Msg::Failed(tag, e),
        };
        let _ = proxy.send_event(UserEvent::Update(msg));
    });
}

// ---------- Versiones ----------

fn parse_version(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

fn is_newer(tag: &str) -> bool {
    parse_version(tag) > parse_version(CURRENT)
}

/// Tag del último release. github.com/<repo>/releases/latest redirige a .../releases/tag/<tag>,
/// así que basta con leer la redirección (sin usar la API ni sus límites).
fn latest_tag() -> Result<String, String> {
    let url = format!("https://github.com/{REPO}/releases/latest");
    let out = run(command(&tool("curl")).args(["-sSI", "--max-time", "30", "-w", "\n%{redirect_url}", &url]))?;
    let redirect = out.lines().last().unwrap_or("").trim();
    redirect
        .rsplit_once("/tag/")
        .map(|(_, tag)| tag.to_string())
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| "no se encontró ningún release".into())
}

// ---------- Instalación ----------

fn install(tag: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("no se encontró el ejecutable: {e}"))?;
    let dir = std::env::temp_dir().join(format!("novaterm-update-{tag}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;

    if cfg!(windows) && installed_with_msi(&exe) {
        install_msi(tag, &dir, &exe)
    } else {
        install_archive(tag, &dir, &exe)
    }
}

/// El .msi instala en "Archivos de programa\NovaTerm".
fn installed_with_msi(exe: &Path) -> bool {
    let exe = exe.to_string_lossy().to_lowercase();
    ["ProgramW6432", "ProgramFiles"].iter().filter_map(std::env::var_os).any(|pf| {
        let dir = Path::new(&pf).join("NovaTerm").to_string_lossy().to_lowercase();
        exe.starts_with(&dir)
    })
}

/// Windows con instalador: ejecuta el .msi nuevo (muestra su barra de progreso y pide permisos de
/// administrador) y al terminar vuelve a abrir NovaTerm. Lo hace un .cmd para que siga
/// funcionando después de que esta ventana se cierre.
fn install_msi(tag: &str, dir: &Path, exe: &Path) -> Result<(), String> {
    let msi = dir.join("novaterm.msi");
    download(tag, "novaterm-windows-x86_64.msi", &msi)?;

    // Respetar las casillas que se eligieron al instalar (el .msi las marca por defecto).
    let mut props = String::new();
    if registry_value("StartMenuShortcut") {
        for (prop, value) in [("DESKTOPSHORTCUT", "DesktopShortcut"), ("STARTUPSHORTCUT", "StartupShortcut")] {
            if !registry_value(value) {
                props.push_str(&format!(" {prop}=\"\""));
            }
        }
    }

    let script = dir.join("update.cmd");
    let body = format!(
        "@echo off\r\nchcp 65001 >nul\r\nmsiexec /i \"{}\" /passive{props}\r\nstart \"\" \"{}\"\r\n",
        msi.display(),
        exe.display()
    );
    fs::write(&script, body).map_err(|e| format!("no se pudo crear {}: {e}", script.display()))?;
    command(&script).spawn().map_err(|e| format!("no se pudo abrir el instalador: {e}"))?;
    Ok(())
}

/// Lee una de las marcas que el .msi guarda en HKLM\Software\Novatech\NovaTerm.
fn registry_value(name: &str) -> bool {
    command(&tool("reg"))
        .args(["query", r"HKLM\Software\Novatech\NovaTerm", "/v", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Portable (Windows .zip / Linux .tar.gz): reemplaza el ejecutable y lo vuelve a abrir.
/// Un ejecutable en uso no se puede sobrescribir, pero sí renombrar: el viejo queda como
/// "novaterm.old" y se borra la próxima vez que arranque NovaTerm.
fn install_archive(tag: &str, dir: &Path, exe: &Path) -> Result<(), String> {
    let (asset, bin) = if cfg!(windows) {
        ("novaterm-windows-x86_64.zip", "novaterm.exe")
    } else {
        ("novaterm-linux-x86_64.tar.gz", "novaterm")
    };
    let archive = dir.join(asset);
    download(tag, asset, &archive)?;
    run(command(&tool("tar")).arg("-xf").arg(&archive).arg("-C").arg(dir))?;
    let new = dir.join(bin);
    if !new.is_file() {
        return Err(format!("{asset} no contiene {bin}"));
    }

    let old = old_path(exe);
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(|e| format!("no se pudo reemplazar {}: {e}", exe.display()))?;
    if let Err(e) = fs::copy(&new, exe) {
        let _ = fs::rename(&old, exe);
        return Err(format!("no se pudo copiar la versión nueva: {e}"));
    }
    Command::new(exe).stdin(Stdio::null()).spawn().map_err(|e| format!("no se pudo abrir la versión nueva: {e}"))?;
    Ok(())
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

fn download(tag: &str, asset: &str, dest: &Path) -> Result<(), String> {
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/{asset}");
    run(command(&tool("curl")).args(["-fsSL", "--max-time", "900", "-o"]).arg(dest).arg(&url))?;
    Ok(())
}

// ---------- Procesos ----------

/// En Windows usa los programas de System32 (por ejemplo, para no tomar el `tar` de Git).
fn tool(name: &str) -> PathBuf {
    if cfg!(windows) {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let path = Path::new(&root).join("System32").join(format!("{name}.exe"));
            if path.is_file() {
                return path;
            }
        }
    }
    PathBuf::from(name)
}

/// Un proceso sin ventana de consola.
fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Ejecuta y devuelve la salida estándar, o el error si terminó mal.
fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("no se pudo ejecutar {:?}: {e}", cmd.get_program()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("{:?} falló: {}", cmd.get_program(), err.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(parse_version("v0.3.0") > parse_version("0.2.2"));
        assert!(parse_version("v0.10.0") > parse_version("0.9.9"));
        assert!(parse_version("v1.0.0") > parse_version("0.99.0"));
        assert!(parse_version("v0.2.2") <= parse_version("0.2.2"));
        assert!(parse_version("v0.2.1") < parse_version("0.2.2"));
    }
}
