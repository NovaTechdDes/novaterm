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
`installer/novaterm.wxs` y agrega las opciones **Abrir con NovaTerm** y **Abrir NovaTerm aquí**
al menú contextual de carpetas en Windows.

## Actualizaciones

NovaTerm revisa los [Releases](https://github.com/NovaTechdDes/novaterm/releases) al abrirse y luego
cada 6 horas. Si hay una versión mayor que la suya, aparece el botón **↑ Actualizar a vX.Y.Z** en la
barra de pestañas. Al apretarlo:

- **Windows (instalado con el .msi):** descarga el `.msi` nuevo, lo ejecuta (pide permiso de
  administrador y respeta las opciones de accesos directos elegidas al instalar) y vuelve a abrir NovaTerm.
- **Windows portable y Linux:** descarga el `.zip` / `.tar.gz`, reemplaza el ejecutable y reinicia.

Solo se considera versión nueva si cambió `version` en `Cargo.toml`. Usa `curl` y `tar`, que ya vienen
con Windows 10 y con Linux. Para desactivarlo, define la variable de entorno `NOVATERM_NO_UPDATE=1`.

## Carpeta inicial

NovaTerm se abre en tu carpeta de usuario. Para elegir otra:

- **Siempre:** define la variable de entorno `NOVATERM_DIR`. En Windows: `setx NOVATERM_DIR "C:\proyectos"`
  (la ven los programas que se abran después). No se pierde al actualizar.
- **Solo esa vez:** pásala como argumento: `novaterm C:\proyectos`. Tiene prioridad sobre la variable.

Si la carpeta no existe, se ignora.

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
| `Ctrl+Shift+T` / botón `+` | Pestaña nueva en la misma carpeta que la activa |
| `Ctrl+Shift+K` / botón `✻ claude` | Pestaña nueva que abre Claude Code en la misma carpeta que la activa |
| `Ctrl+Shift+X` / botón `✦ codex` | Pestaña nueva que abre Codex en la misma carpeta que la activa |
| `Ctrl+Shift+W` / `×` / clic central en la pestaña | Cerrar pestaña |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Pestaña siguiente / anterior |
| Arrastrar una pestaña | Cambiarla de lugar |
| Arrastrar una pestaña fuera de la ventana | Pasarla a una ventana nueva (con la ventana maximizada: soltarla sobre el texto) |
| `Ctrl+V` / `Ctrl+Shift+V` | Pegar texto, archivos (su ruta) o una imagen (se guarda como PNG temporal y se escribe su ruta) |
| `Ctrl+Shift+C` | Copiar |
| `Ctrl+F` | Buscar texto en la pestaña activa y su historial; Enter siguiente, Mayús+Enter anterior, Esc cierra |
| Clic derecho | Copia si hay selección; si no, pega |
| Doble / triple clic | Seleccionar palabra / línea |
| Arrastrar la selección por encima o por debajo del texto / rueda mientras se selecciona | Seleccionar más allá de lo que se ve (la pantalla se desplaza) |
| `Mayús` + clic | Extender la selección hasta ese punto |
| `Ctrl` + clic en un enlace | Abrirlo en el navegador |
| `Shift+Enter` | Salto de línea dentro de Claude Code |
| `Shift+RePág` / `Shift+AvPág` / rueda del ratón | Recorrer el historial |
| `Ctrl` + `+` / `-` / `0` | Agrandar / achicar / restablecer el tamaño de letra |
| Arrastrar un archivo a la ventana | Escribe su ruta |

## Estructura

| Archivo | Qué hace |
|---|---|
| `src/main.rs` | La ventana, las pestañas, los atajos, el ratón y el portapapeles |
| `src/session.rs` | Cada pestaña: una shell en un PTY (Linux) o en ConPTY (Windows) |
| `src/cwd.rs` | Averigua en qué carpeta está la shell de una pestaña |
| `src/render.rs` | Dibuja el texto, los colores, el cursor, la selección y la barra de pestañas |
| `src/blocks.rs` | Dibuja los bloques (`█ ▀ ▄`) sin huecos, para que los códigos QR se puedan leer |
| `src/input.rs` | Convierte las teclas en las secuencias que esperan los programas de terminal |
| `src/links.rs` | Encuentra los enlaces web en el texto y los abre en el navegador |
| `src/paste.rs` | Guarda como PNG las imágenes pegadas y borra las de más de 7 días |
| `src/font.rs` | Fuente incluida, fuentes de respaldo bajo demanda y caché de letras |
| `src/colors.rs` | El tema oscuro y la paleta de 256 colores |
| `src/update.rs` | Busca versiones nuevas en GitHub Releases y actualiza con un clic |

La fuente incluida es DejaVu Sans Mono (ver `assets/fonts/LICENSE-DejaVu.txt`).
