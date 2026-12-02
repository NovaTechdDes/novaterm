<img src="assets/icon/icon.png" width="96" alt="Icono de NovaTerm">

# NovaTerm

Terminal ligera para **Linux y Windows**, hecha 100 % en Rust y pensada para usar **Claude Code**.

- Dibuja todo con la CPU (sin GPU ni OpenGL).
- Solo redibuja cuando algo cambia, así que en reposo no consume CPU.
- Usa unos 15 MB de RAM y el binario ocupa unos 4 MB.

## Descargar

Los binarios para Linux y Windows están en [Releases](https://github.com/NovaTechdDes/novaterm/releases).
Se compilan solos con GitHub Actions en cada push a `main`; para publicar una versión nueva, sube
`version` en `Cargo.toml`.

En Windows lo más cómodo es el instalador `novaterm-windows-x86_64.msi`: instala NovaTerm en
`Archivos de programa`, lo agrega al menú Inicio y ofrece dos opciones (marcadas por defecto):

- **Crear un acceso directo en el escritorio.**
- **Abrir NovaTerm al iniciar Windows**: al encender la computadora e iniciar sesión se abre una terminal.

Se desinstala desde *Configuración → Aplicaciones*. El instalador se genera con WiX a partir de
`installer/novaterm.wxs`.

## Compilar

```bash
# Linux (Ubuntu/Debian): requisitos
sudo apt install -y build-essential pkg-config

cargo build --release
./target/release/novaterm
```

En Windows basta con instalar Rust (rustup) y ejecutar `cargo build --release`. El ejecutable queda en
`target\release\novaterm.exe`.

## Atajos

| Atajo | Acción |
|---|---|
| `Ctrl+Shift+T` / botón `+` | Pestaña nueva |
| `Ctrl+Shift+K` / botón `✻ claude` | Pestaña nueva que abre Claude Code |
| `Ctrl+Shift+W` / `×` / clic central en la pestaña | Cerrar pestaña |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Pestaña siguiente / anterior |
| `Ctrl+Shift+C` / `Ctrl+Shift+V` | Copiar / pegar |
| Clic derecho | Copia si hay selección; si no, pega |
| Doble / triple clic | Seleccionar palabra / línea |
| `Shift+Enter` | Salto de línea dentro de Claude Code |
| `Shift+RePág` / `Shift+AvPág` / rueda del ratón | Recorrer el historial |
| `Ctrl` + `+` / `-` / `0` | Agrandar / achicar / restablecer el tamaño de letra |
| Arrastrar un archivo a la ventana | Escribe su ruta |

## Estructura

| Archivo | Qué hace |
|---|---|
| `src/main.rs` | La ventana, las pestañas, los atajos, el ratón y el portapapeles |
| `src/session.rs` | Cada pestaña: una shell en un PTY (Linux) o en ConPTY (Windows) |
| `src/render.rs` | Dibuja el texto, los colores, el cursor, la selección y la barra de pestañas |
| `src/input.rs` | Convierte las teclas en las secuencias que esperan los programas de terminal |
| `src/font.rs` | Fuente incluida, fuentes de respaldo bajo demanda y caché de letras |
| `src/colors.rs` | El tema oscuro y la paleta de 256 colores |

La fuente incluida es DejaVu Sans Mono (ver `assets/fonts/LICENSE-DejaVu.txt`).
