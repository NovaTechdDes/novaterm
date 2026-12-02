//! Imágenes del portapapeles: se guardan como PNG temporal para poder pegar su ruta.

use std::fs::{self, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PREFIX: &str = "novaterm-imagen-";
/// Las imágenes pegadas se borran al abrir NovaTerm pasado este tiempo.
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// Guarda los píxeles RGBA en un PNG dentro de la carpeta temporal y devuelve su ruta.
pub fn save_png(width: usize, height: usize, rgba: &[u8]) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let path = std::env::temp_dir().join(format!("{PREFIX}{}-{stamp}.png", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    // En Linux /tmp es compartido: solo el usuario puede leer la imagen.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;
    let result = encode(file, width, height, rgba);
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result.map(|()| path)
}

fn encode(file: fs::File, width: usize, height: usize, rgba: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut enc = png::Encoder::new(BufWriter::new(file), width.try_into()?, height.try_into()?);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut writer = enc.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(())
}

/// Borra las imágenes viejas que dejó NovaTerm en la carpeta temporal.
pub fn cleanup() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(PREFIX) || !name.ends_with(".png") {
            continue;
        }
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
        if age.is_some_and(|a| a > MAX_AGE) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Ruta lista para escribir en la terminal, entre comillas si tiene espacios.
pub fn quote_path(path: &Path) -> String {
    let p = path.to_string_lossy();
    if p.contains(' ') { format!("\"{p}\" ") } else { format!("{p} ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_readable_png() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255];
        let path = save_png(2, 1, &rgba).unwrap();
        let file = std::io::BufReader::new(fs::File::open(&path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut out = [0; 8];
        reader.next_frame(&mut out).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(out, rgba);
    }

    #[test]
    fn rejects_bad_pixel_count() {
        assert!(save_png(2, 2, &[0; 4]).is_err());
    }

    #[test]
    fn quotes_paths_with_spaces() {
        assert_eq!(quote_path(Path::new("a b.png")), "\"a b.png\" ");
        assert_eq!(quote_path(Path::new("ab.png")), "ab.png ");
    }
}
