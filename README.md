# Downloader Pro: gestor de descargas moderno

**Descargar:** el instalador para Windows está en [Releases](https://github.com/dotcom350/downloader-pro/releases/latest) (`Downloader-Pro-Setup-<versión>.exe`). La app instalada se actualiza sola desde ahí (§4.9).

**Enlaces:** [web del autor](https://1link.fit/portfolio) · [donaciones](https://1link.fit/donate) · Licencia [MIT](LICENSE)

Es un gestor de descargas de escritorio para Windows, escrito en **Rust** con **eframe/egui**. Hace lo mismo que un gestor clásico:

- Bajar cada archivo por varias conexiones a la vez.
- Ordenar las descargas por categorías.
- Gestionar una cola, con programador por horas y límite de velocidad.
- Pausar y reanudar.

Además añade:

- Vídeos por streaming (HLS, `.m3u8`).
- YouTube, a través del ayudante gratuito yt-dlp.
- Avisos cuando copias enlaces.
- Una extensión propia para Chrome/Edge que detecta los vídeos de las webs y los envía a la aplicación. En YouTube, su botón «Descargar» va debajo del vídeo, junto a «Me gusta» y «Compartir», y muestra por dónde va la descarga.
- Una ventana flotante pequeña con el progreso mientras descarga, que al terminar avisa con botones para abrir el archivo o su carpeta (todo configurable).
- «Borrar todos los datos» desde la propia app, y un desinstalador que lo quita todo.
- Un **reproductor y visor propio**: vídeos, música, imágenes, PDF, texto y Word se abren dentro de la app (se puede desactivar).
- Fondo **desenfocado** detrás de las ventanas de la app.
- Interfaz en **inglés y español**, con modo **claro, oscuro o como el sistema**.
- Un **instalador para Windows** (por usuario, sin permisos de administrador) cuya primera pantalla es elegir el idioma.
- Iconos de [Reicon](https://reicon.dev) y la fuente Inter.

**Nombre.** La app se llamaba «Descargador» y ahora es **Downloader Pro**. Por compatibilidad se mantienen los nombres internos:

- la carpeta de datos `%APPDATA%\DescargadorModerno` (tu lista y tus ajustes siguen ahí);
- la cabecera `X-Descargador` y el identificador `"app": "Descargador"` del `/ping`, que usa la extensión;
- los nombres de los paquetes de Cargo (`-p descargador`, `-p descargador-setup`) y las variables `DESCARGADOR_*`.

Si ya tenías guardada una carpeta de descargas, se sigue usando; la nueva carpeta por defecto solo se aplica a quien no tenga una.

---

## 1. Compilar, probar y empaquetar

Necesitas Rust (stable) con `cargo`. El proyecto es un *workspace* con dos programas: la aplicación (`descargador`) y el instalador (`descargador-setup`, en `installer/`).

```powershell
git clone https://github.com/dotcom350/downloader-pro.git
cd downloader-pro
cargo build                              # app de desarrollo      -> target\debug\downloader-pro.exe
cargo build --release -p descargador     # app optimizada         -> target\release\downloader-pro.exe
cargo build --release -p descargador-setup   # instalador (incluye la app de release; compílala antes)
cargo test --workspace                   # pruebas de la app y del instalador
```

**Empaquetar todo de una vez** (pruebas, app, instalador y copia a `dist\`):

```powershell
powershell -ExecutionPolicy Bypass -File .\build-installer.ps1
# -> dist\downloader-pro.exe  y  dist\Downloader-Pro-Setup-<versión>.exe  (con su SHA-256)
```

El instalador **no está firmado digitalmente**. Para distribuirlo sin el aviso de SmartScreen hay que firmar `dist\*.exe` con un certificado propio (`signtool`).

En la versión `--release` no aparece ventana de consola (`windows_subsystem = "windows"`). Los dos `.exe` llevan icono, manifiesto (DPI por monitor, rutas largas, sin elevación) e información de versión (`resources/`, `build.rs`).

### Opciones de línea de órdenes de la app (`src/main.rs`)

| Opción | Qué hace |
|---|---|
| *(ninguna)* | Abre la aplicación normal. Si ya hay una copia abierta (aunque esté en segundo plano), le pide que muestre su ventana y se cierra: solo funciona una copia a la vez. |
| `--background` | Arranca en segundo plano: sin ventana visible, con el icono en el área de notificación. Es lo que usa el inicio con Windows. |
| `--screenshot <archivo.png>` | Abre la ventana sin quitar el foco, dibuja unos fotogramas, guarda una captura y se cierra. Si la lista está vacía, enseña filas de ejemplo que nunca se guardan. |
| `--write-extension` | Escribe la extensión del navegador en su carpeta e imprime la ruta (lo usa el instalador). |
| `--download <url> [carpeta]` | Descarga un archivo sin ventana e imprime el progreso. Sirve para probar el motor. |
| `--qualities <url de YouTube>` | Muestra las calidades que ofrece un vídeo (las mismas que en la ventana). |

(`--render-logo` ya no existe: los logos se generan con `make_assets`, ver §9.)

Variables de entorno:

| Variable | Para qué |
|---|---|
| `DESCARGADOR_DATA_DIR=<carpeta>` | Usa otra carpeta de datos en lugar de `%APPDATA%\DescargadorModerno` (pruebas). |
| `DESCARGADOR_LANG=en\|es` | Idioma si aún no hay uno guardado en los ajustes. |
| `DESCARGADOR_RUN_KEY=<clave>` | Usa otra clave bajo `HKCU` en lugar de `…\CurrentVersion\Run` para el inicio con Windows (pruebas). |
| `DESCARGADOR_OPEN_FILE=<archivo>` | Abre ese archivo en el visor al arrancar (pruebas y capturas). |
| `DESCARGADOR_PORT=<puerto>` | Escucha en otro puerto en lugar de 47321 (pruebas: así una copia de prueba nunca se cruza con la que tienes abierta; la extensión siempre usa 47321). |

Solo junto con `--screenshot` (capturas de prueba):
`DESCARGADOR_PREVIEW_THEME=light|dark`, `DESCARGADOR_PREVIEW_LANG=en|es`, `DESCARGADOR_PREVIEW_SIZE=<ancho>x<alto>`, `DESCARGADOR_PREVIEW_SCALE=1.5`, `DESCARGADOR_PREVIEW_EMPTY=1`, `DESCARGADOR_PREVIEW_DIALOG=settings|settings-notices|settings-data|add|browser|scheduler|delete|about|wipe|quick|activity` (`quick`: la ventana flotante de descarga, con `DESCARGADOR_PREVIEW_ADD` y `DESCARGADOR_PREVIEW_TITLE`; `activity`: la ventana de progreso con el aviso de terminada), `DESCARGADOR_PREVIEW_ADD=<url>`, `DESCARGADOR_PREVIEW_LINK=<url>`, `DESCARGADOR_PREVIEW_BROWSER=1`.

---

## 2. Estructura de carpetas

```
app/
├── Cargo.toml / Cargo.lock    dependencias y workspace (app + installer)
├── build.rs                   incrusta icono, manifiesto y versión en downloader-pro.exe
├── build-installer.ps1        pruebas + compilación + copia a dist\
├── README.md / MECHANICS.md / mechanics.json
├── src/
│   ├── main.rs        arranque, idioma inicial, opciones de línea de órdenes
│   ├── app.rs         estado, acciones, diálogos y bucle de cada fotograma
│   ├── app_views.rs   ventana principal: panel lateral, cabecera, portada, tarjetas, filtros, tabla, detalles, barra de estado
│   ├── app_activity.rs ventana de actividad (progreso y aviso al terminar), /status para la extensión, «Borrar todos los datos»
│   ├── backdrop.rs    fondo desenfocado detrás de los diálogos (captura de la ventana, desenfoque en la CPU)
│   ├── theme.rs       tokens de diseño (colores, espacios, radios), fuentes Inter, iconos, controles propios
│   ├── i18n.rs        textos en inglés/español (locales/*.json), formatos de números y fechas
│   ├── model.rs       datos guardados: descargas, ajustes (incluido idioma y tema), categorías
│   ├── player.rs      motor del reproductor: FFmpeg decodifica imagen y sonido, cpal saca el sonido, sincronía con el reloj del audio
│   ├── viewer.rs      visor propio: vídeo y música (con player.rs), imágenes, PDF (lector de Windows), texto y Word
│   ├── engine.rs      motor de descarga HTTP por partes y limitador de velocidad
│   ├── hls.rs         vídeos por streaming (.m3u8)
│   ├── ytdlp.rs       YouTube a través de yt-dlp (+ FFmpeg)
│   ├── server.rs      receptor local de enlaces del navegador e instalación de la extensión
│   ├── desktop.rs     segundo plano en Windows: icono del área de notificación, inicio con Windows, una sola copia
│   └── update.rs      actualizaciones desde GitHub y enlaces (repositorio, web, donaciones)
├── locales/           en.json y es.json (las mismas claves; una prueba lo comprueba)
├── resources/         manifiestos de Windows y generador del recurso .rc (winres.rs)
├── installer/         el instalador/desinstalador (crate descargador-setup)
│   ├── build.rs       incluye target\release\downloader-pro.exe como carga útil
│   └── src/           main.rs (CLI), ui.rs (asistente), ops.rs (instalar/deshacer/desinstalar), sys.rs (Windows), text.rs (textos)
├── extension/         extensión del navegador (Manifest V3), ver §4.6
├── examples/make_assets.rs   genera logos, icono .ico y gráficos a partir de assets/png
├── assets/
│   ├── png/           imágenes de partida (referencias de diseño, logo, cintas, nube)
│   ├── brand/         gráficos generados: logo-*.png, app.ico, hero.jpg, ribbon-*.png, cloud-*.png
│   ├── fonts/         Inter (licencia OFL)
│   └── icons/         iconos Reicon en SVG + licencia MIT (heart.svg y code.svg son propios)
├── docs/screenshots/  capturas de la app, el instalador y la extensión (datos de ejemplo)
└── shots/             capturas de pruebas antiguas (no forman parte del programa)
```

---

## 3. Dónde guarda las cosas

| Qué | Dónde |
|---|---|
| Programa instalado | `%LOCALAPPDATA%\Programs\Downloader Pro\` (`downloader-pro.exe` y `uninstall.exe`) |
| Lista de descargas y ajustes (idioma y tema incluidos) | `%APPDATA%\DescargadorModerno\datos.json` (se escribe a un `.tmp` y luego se renombra) |
| Extensión del navegador lista para cargar | `%APPDATA%\Downloader Pro\Extension\` (antes de la 1.3 era `%APPDATA%\DescargadorModerno\extension-navegador\`; si existe, se sigue actualizando para no romper una extensión ya cargada desde ahí) |
| Actualizaciones descargadas | `%APPDATA%\DescargadorModerno\updates\` (el instalador nuevo y `update.log`; se limpia tras actualizar) |
| Ayudantes yt-dlp / FFmpeg / Deno y su caché | `%APPDATA%\DescargadorModerno\ayudantes\` (la caché de yt-dlp en `cache\` y la de Deno en `deno-cache\`, para no dejar nada en tu perfil) |
| Archivos descargados | `%USERPROFILE%\Downloads\Downloader Pro\` y una subcarpeta por categoría |
| Descargas a medias | junto al destino, con extensión `.part` |
| Registro (solo usuario actual) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\DownloaderPro` (Aplicaciones instaladas) y `HKCU\Software\DownloaderPro` |
| Inicio con Windows | valor `Downloader Pro` = `"<carpeta>\downloader-pro.exe" --background` en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` |

---

## 4. Cómo funciona por dentro

### 4.1 Datos (`model.rs`)

- **`Download`**: una descarga. Guarda:
  - dirección, nombre, carpeta y categoría;
  - tamaño, bytes recibidos y estado (`Queued`, `Connecting`, `Downloading`, `Paused`, `Complete`, `Error`);
  - si se puede reanudar y la lista de **partes** (`Segment { start, pos, end }`);
  - número de conexiones, si está en la cola, la página de origen (`referer`) y, para YouTube, la calidad pedida (`yt_format`).
- **`Settings`**:
  - carpeta de descargas y conexiones (8 por defecto);
  - limitador on/off y KB/s;
  - archivos a la vez en la cola (1–10), reintentos y tiempo de espera;
  - programador (hora de inicio y de parada);
  - aviso de enlaces copiados y tema (`System`, `Light` o `Dark`).
- **`Category`**: General, Comprimidos, Documentos, Música, Programas y Vídeo. Cada una tiene su lista de extensiones (las mismas que el original), su subcarpeta, su icono y su color.
- Funciones de formato: tamaños, velocidad, tiempo restante (`x min y s`), nombre a partir de la URL y limpieza de caracteres no válidos.

### 4.2 Motor de descarga (`engine.rs`)

Cada descarga se ejecuta en su propio hilo (`engine::start`), que devuelve un `Job` compartido con la ventana. El `Job` contiene la bandera de parada, la tabla de partes, el estado de cada conexión y la información del archivo.

1. **Sondeo.** Se pide `GET` con `Range: bytes=0-`. Si el servidor responde **206**, admite partes: el tamaño se lee de `Content-Range` y la descarga se puede reanudar. Si responde 200, no admite partes. El nombre sale de `Content-Disposition` o, si no hay, de la URL final. La categoría y la carpeta se eligen con ese nombre. Si el nombre ya existe, se usa `nombre (1).ext`.
2. **Descarga por partes.** El archivo `.part` se crea con su tamaño final y se divide en N partes iguales (N = número de conexiones; ninguna parte menor de 256 KiB). Cada conexión es un hilo que pide su rango y escribe en su posición del archivo.
3. **Reparto dinámico.** Cuando una conexión termina su parte, coge una parte sin dueño o **la mitad de la parte más grande que quede**, si esa parte mide al menos 512 KiB. Así todas las conexiones siguen ocupadas hasta el final.
4. **Errores.** Si una conexión falla o se agota el tiempo, espera 2 s y vuelve a pedir desde donde iba. Tras *N* fallos seguidos (10 por defecto), la descarga pasa a error.
5. **Sin partes.** Si el servidor no admite partes o no dice el tamaño, se baja con una sola conexión de principio a fin.
6. **Final.** Se comprueba que no falte nada y el `.part` se renombra al nombre definitivo.
7. **Pausa y reanudación.** Al detener se guardan las partes. Al reanudar se reutilizan si el tamaño coincide y el `.part` sigue ahí.
8. **Limitador.** Es común a todas las descargas. Cuenta los bytes recibidos y hace dormir a los hilos que van por delante del límite.

### 4.3 Vídeos por streaming HLS (`hls.rs`)

Se usa cuando la URL acaba en `.m3u8` o el servidor responde con tipo `mpegurl`:

- Si la lista ofrece varias calidades, se elige la de mayor `BANDWIDTH`.
- Se leen los trozos, incluidos `#EXT-X-BYTERANGE` y `#EXT-X-MAP` (inicio de MP4 fragmentado).
- Los trozos se bajan en paralelo (hasta 6 conexiones) y se escriben **en orden** en un solo archivo: `.ts`, o `.mp4` si hay `EXT-X-MAP`.
- Los vídeos cifrados (`#EXT-X-KEY` con método distinto de `NONE`) se rechazan con un mensaje claro.

### 4.4 YouTube (`ytdlp.rs`)

YouTube envía la imagen y el sonido por separado, así que la app usa tres componentes libres. **No hay que instalar nada a mano.** Unos segundos después de arrancar, la app comprueba qué falta y lo **descarga sola** en segundo plano (si falla, lo avisa y lo vuelve a intentar en el siguiente arranque). Mientras tanto, la ventana «Añadir URL» enseña el progreso; si aún falta algo, ofrece «Instalar componentes de YouTube». Todo va a `%APPDATA%\DescargadorModerno\ayudantes`:

- **yt-dlp** (desde sus versiones oficiales de GitHub). La app usa **siempre su propia copia**, nunca una instalada en el sistema, porque las copias antiguas son la causa habitual del error «HTTP 403 Forbidden». Se actualiza sola (`yt-dlp -U`) como mucho una vez al día, y enseguida después de un 403.
- **FFmpeg** (compilaciones del proyecto yt-dlp), para unir imagen y sonido en un `.mp4`. Si ya está en el `PATH`, se usa ese.
- **Un motor JavaScript.** yt-dlp lo necesita para desbloquear los formatos de YouTube; sin él, YouTube rechaza las mejores calidades con 403 o solo ofrece imágenes. Se usa **Deno** propio (de su versión oficial de GitHub) o, si el equipo ya tiene Deno, Node o Bun, ese, y entonces no se descarga nada. Se le pasa a yt-dlp con `--js-runtimes`.

Cada orden de yt-dlp lleva además `--extractor-retries 5 --socket-timeout 30`, para aguantar conexiones con YouTube que se cortan, y `--encoding utf-8`. Sin esto último, yt-dlp escribe por la tubería en la página de códigos de Windows: un título con acentos no era UTF-8 válido, la app dejaba de leer, la tubería se cerraba y la descarga fallaba con «[Errno 22] Invalid argument». Ahora además la app lee la salida byte a byte (con `from_utf8_lossy`) y nunca deja de leerla antes de que yt-dlp termine. Desde la 1.4, yt-dlp recibe `--cache-dir ayudantes\cache` y Deno `DENO_DIR=ayudantes\deno-cache`: sus cachés quedan dentro de la carpeta de la app y se borran con «Borrar todos los datos».

- **`info()`.** Ejecuta `yt-dlp -J` y construye la lista de calidades: 4K, 2K, HD… y «Solo el sonido» (m4a). Sin FFmpeg solo ofrece formatos con imagen y sonido juntos (calidades bajas).
- **Formato de la imagen.** YouTube también manda imagen **AV1** dentro de archivos .mp4, y Windows no la muestra sin un códec extra: el vídeo se oía pero no se veía. Desde la 1.4.1 cada calidad pide, en este orden: H.264 (`avc1`) de esa altura, VP9 de esa altura, H.264 o VP9 más bajos, y AV1 solo si no hay otra cosa; el sonido es AAC (m4a). Las calidades guardadas por versiones anteriores (en la cola o para reintentar) se pasan al orden nuevo al empezar.
- **Mismo vídeo otra vez.** Si el archivo terminado ya existe, yt-dlp no descarga nada («has already been downloaded») y se quedaba el archivo viejo (con su imagen AV1). Desde la 1.4.2 la descarga nueva recibe su propio nombre, «Título (1).mp4»; los trozos de una descarga sin terminar no cuentan, así que pausar y reanudar conserva el nombre.
- **`run()`.**
  1. Lanza yt-dlp con una plantilla de progreso propia (`PROG …`), `--print before_dl:NAME`, `--print before_dl:SIZES` y `--print after_move:FINAL`.
  2. Lee esas líneas para mostrar el progreso, el título real y la ruta final. `SIZES` da, antes de empezar, el tamaño de cada parte (imagen y sonido se bajan una detrás de otra): el porcentaje cuenta las dos desde el principio y no vuelve atrás al empezar el sonido. El tamaño de cada parte es el exacto que da yt-dlp al bajarla, si no el anunciado y, si tampoco hay, su estimación.
  3. Al pulsar «Detener» cierra yt-dlp; `--continue` permite reanudar.
  4. Aplica el limitador de velocidad con `--limit-rate`.

### 4.5 Receptor del navegador (`server.rs`)

- Escucha **solo en este equipo**: `127.0.0.1:47321`.
  - `GET /ping` responde si la aplicación está abierta.
  - `POST /add` recibe un JSON `{url, title, page, type}`.
  - `GET /show` y `GET /quit`: otra copia de la app pide mostrar la ventana; el instalador pide cerrar la app antes de actualizarla. Mismas reglas que `/add`.
  - `GET /status`: las descargas en curso (o en la cola en marcha) y las que terminaron en la última media hora, como `{"downloads":[{id, name, url, page, state, progress, done, total, speed}]}`; `state` es `queued`, `connecting`, `downloading`, `paused`, `complete` o `error`. Lo usa la extensión para enseñar el progreso. Mismas reglas que `/add`, así que una página web no puede leer tu lista.
- **Seguridad.** Solo se aceptan peticiones con la cabecera `X-Descargador` y que vengan de una extensión (cabecera `Origin` `chrome-extension://…`) o sin origen. Una página web normal no puede enviar enlaces. Las URL que no son `http(s)` se rechazan.
- Cada enlace recibido abre una **ventana flotante pequeña** (no la ventana principal), siempre encima, en la esquina inferior derecha, aunque la app esté en segundo plano (§4.7):
  - nombre (del título de la página) y URL (con la URL completa al pasar el puntero);
  - si es YouTube, la calidad;
  - «Guardar en» con «Examinar…» y la casilla «Recordar esta carpeta para próximas descargas» (guarda `fixed_dir` en los ajustes: desde entonces todas las descargas van a esa carpeta en vez de a las subcarpetas por categoría; se quita en Configuración → General);
  - «Descargar ahora», «Más opciones» (abre la ventana «Añadir URL» completa) y «Cancelar» (o `Esc`);
  - la página se usa como `Referer`. Si llegan varios enlaces, se muestran de uno en uno («N enlaces más en espera»).
- `write_extension()` copia la extensión, incluida en el programa con `include_bytes!`, a `%APPDATA%\Downloader Pro\Extension`.

### 4.6 Extensión del navegador (`extension/`)

Funciona en Chrome, Edge, Brave y Opera (Manifest V3). Sus permisos no cambiaron con el rediseño.

- **`i18n.js`.** Textos en inglés y español y la lógica de idioma y tema. Por defecto, «Igual que la aplicación»: el `/ping` de la app devuelve su idioma y tema, y la extensión los guarda en `chrome.storage.local`. También se puede elegir idioma (inglés/español) y tema (claro/oscuro/sistema) a mano. El nombre y la descripción de la tienda usan `_locales/`.
- **`background.js`.** Vigila las respuestas de red y guarda por pestaña los vídeos, audios y listas HLS (descarta trozos de streaming y archivos de menos de 300 KB). Pone el número en el icono, mantiene traducido el menú contextual «Descargar con Downloader Pro», envía los enlaces a la app y comprueba la conexión (como mucho una vez por minuto). Pregunta a la app el progreso (`/status`, guardado menos de un segundo para no repetir la pregunta). Al instalarse abre la página de bienvenida.
- **`content.js`.**
  - El botón «Descargar» (solo la palabra, en el idioma elegido) sobre cada vídeo o audio visible, con menú si hay varios archivos. Si hay 3 o más vídeos en pantalla, o el vídeo es pequeño, solo se ve un icono de descarga redondo en su esquina superior derecha. Si la esquina del vídeo sale de la pantalla al desplazarte, el botón se esconde (antes se quedaba flotando sobre la cabecera de la página).
  - **YouTube:** en la página de un vídeo, el botón va **debajo del vídeo, junto a «Me gusta» y «Compartir»**, con el estilo de los botones de YouTube (claro u oscuro según YouTube) y el logo de la app; entonces el reproductor no lleva botón encima. YouTube cambia de vídeo sin cargar otra página (evento `yt-navigate-finish`) y redibuja esa fila: el botón se vuelve a colocar solo. Se puede volver al botón sobre el vídeo en las opciones.
  - **Progreso:** después de enviar un vídeo, su botón muestra «Enviando…», «En Downloader Pro» (mientras eliges carpeta o calidad), el porcentaje con una barra de fondo, «En cola», «En pausa», «Descargado» o «Falló». En modo icono, el progreso es un anillo. Pregunta cada 1,5 s solo mientras sigue algo enviado y la pestaña está a la vista; al abrir una página también comprueba una vez si su vídeo ya se está descargando (por ejemplo, enviado desde el panel o el menú contextual). Los vídeos de YouTube se reconocen por su identificador, sea cual sea el enlace.
  - Los avisos («Enviado a Downloader Pro», «Downloader Pro no está abierto»…), con los colores del tema elegido.
  - **La página no puede cambiar los botones** (desde la 1.6.1 de la extensión):
    - Cada botón es un elemento con un nombre de etiqueta aleatorio y un *shadow root* cerrado. Su propio aspecto (`all: initial` más lo que necesita) se pone desde dentro, con `:host { … !important }`. En la cascada de CSS eso gana a cualquier regla de la página e incluso a los estilos `!important` que sus scripts pongan en el elemento. Si la página lo quita, se vuelve a poner.
    - Lo de dentro se construye con llamadas al DOM y hojas de estilo construidas (`adoptedStyleSheets`), sin `innerHTML` ni elementos `<style>`. Así no depende de *Trusted Types* ni de la política de seguridad (CSP) de la página. Los iconos se crean con `createElementNS` a partir de `icons.js`. La letra es `system-ui`, que una página no puede redefinir con `@font-face`.
    - El script se carga en `document_start`, antes que los de la página, y escucha primero (fase de captura en `window`). Los clics y las teclas sobre los botones no llegan a la página (por ejemplo, no pausan su vídeo) y la página no puede bloquearlos. Solo cuentan los clics reales (`isTrusted`): un clic falsificado por la página no envía nada.
- **`popup.html/js`.** Estado de la conexión (Conectando, Conectado, Desconectado, App no disponible), aviso con «Reintentar» si la app no responde, **«Descargas»** (las que están en curso, con porcentaje, barra, tamaño y velocidad; también las de la cola y las terminadas hace poco; se actualiza cada segundo), lo detectado en la pestaña y el interruptor «Botón sobre los vídeos».
- **`options.html/js`.** Bienvenida (`?welcome=1`), conexión, idioma, tema, el interruptor, **«En YouTube»** (botón debajo del vídeo o encima, y «Mostrar el progreso de la descarga en el botón») y cómo se usa.
- **`ui.css`.** Los mismos tokens de color que la app, con soporte de alto contraste (`forced-colors`) y movimiento reducido.
- **Instalación.** En `chrome://extensions` (o `edge://extensions`), activa el «Modo de desarrollador», pulsa «Cargar descomprimida» y elige `%APPDATA%\Downloader Pro\Extension`. Cada vez que la app arranca reescribe esa carpeta con la versión de la extensión que trae; el navegador la recarga al reiniciarse o con el botón ⟳ de su tarjeta en `chrome://extensions`. Ni la app ni el instalador instalan nada en el navegador por su cuenta. Carga esa carpeta y no `extension/` del código: la app añade allí las fuentes Inter y las licencias.

### 4.7 Ventana (`app.rs`, `app_views.rs`, `theme.rs`, `i18n.rs`)

- **Cada fotograma** (`App::update`): aplica idioma y tema, sincroniza los `Job` con la lista, revisa portapapeles y navegador, hace funcionar programador y cola, dibuja y guarda cada pocos segundos y al cerrar.
- **Diseño** (referencias: `assets/png/Cobalt download manager dashboard.png` y `Dark mode download manager interface.png`):
  - panel lateral con logo, categorías, estados, cola, estado del navegador y Configuración;
  - cabecera con título, buscador, botón de tema y menú;
  - portada «Todo listo para descargar» con «Añadir URL» y tarjetas de totales;
  - filtros (Todas, En curso, Completadas, Con errores) y selector de columnas;
  - tabla virtualizada (Archivo, Tamaño, Estado, Restante, Velocidad, Último intento, Descripción) con menú contextual; al dejar el puntero sobre «Último intento» se ve la fecha completa;
  - panel de detalles con progreso, cifras, conexiones y mapa de partes;
  - barra de estado con velocidad total, cola, programador y limitador.
- **Adaptable:** el panel lateral se estrecha y pasa a solo iconos por debajo de 1060 px de ancho; la portada, las tarjetas y los detalles se compactan en ventanas bajas, y el contenido se desplaza si no cabe. Probado a 1536×960, 1280×800, 1000×700, 800×600 y al 150 % de escala.
- **Idioma:** inglés y español (`locales/*.json`, 370 claves). Se elige en Configuración → General y se aplica al momento; números y fechas siguen el idioma (`700.00 MB` / `700,00 MB`, `Dec 4` / `04 dic`).
- **Tema:** Sistema, Claro u Oscuro. «Sistema» sigue a Windows; con alto contraste de Windows se usan bordes y foco reforzados.
- **Accesibilidad:** todo se maneja con teclado (`Insert`/`Ctrl+N` añadir, `Supr` eliminar, `↑`/`↓` mover, `Intro` abrir o reanudar, `Ctrl+F` buscar), con foco visible, y los controles propios informan su nombre y estado a los lectores de pantalla. Los estados nunca dependen solo del color.
- **Segundo plano** (`desktop.rs`):
  - Cerrar la ventana no cierra la app: se minimiza, sale de la barra de tareas y de Alt+Tab, y sigue descargando, recibiendo los enlaces del navegador y haciendo funcionar la cola y el programador. La primera vez lo avisa con una notificación. Se desactiva en Configuración → General → En segundo plano.
  - Icono en el área de notificación: clic para abrir la ventana; clic derecho → «Abrir Downloader Pro» / «Salir». «Salir» pausa las descargas activas, guarda y cierra de verdad.
  - Inicio con Windows en segundo plano (`--background`): lo activa el instalador y se cambia en Configuración → General.
  - **Fondo desenfocado** (`backdrop.rs`): detrás de cada diálogo (Configuración, Acerca de, borrar, programador…) la ventana se ve desenfocada en vez de solo oscurecida. egui no puede desenfocar lo que dibuja, así que al abrirse un diálogo la app se fotografía una vez sin él (`ViewportCommand::Screenshot`; ese único fotograma el diálogo se aparta con `set_transform_layer`), reduce la foto a unos 400 píxeles de ancho, le aplica tres desenfoques de caja (parecen uno gaussiano) y la dibuja estirada, con suavizado y un tinte del tema. Se reutiliza mientras haya un diálogo abierto y se repite si cambia el tamaño de la ventana. Se desactiva en Configuración → General («Desenfocar el fondo de las ventanas»); entonces el fondo solo se oscurece, como antes.
  - **Ventana de actividad** (`app_activity.rs`): mientras hay descargas y la ventana principal no está delante (en segundo plano, minimizada o detrás de otra), aparece una ventana pequeña sin bordes, siempre encima, en una esquina de la pantalla. Tiene «Descargando N archivos», cada descarga con su barra, porcentaje, tamaño, velocidad y tiempo restante (hasta 4, y «y N más»), y los botones «Abrir Downloader Pro» y cerrar. Al terminar una descarga, **esa misma ventana** pasa a «Descarga terminada» con «Abrir» y «Ver en la carpeta» (o dice que no pudo terminar). Se cierra sola a los 10 s si no queda nada descargando, o con la ×; vuelve con la siguiente descarga. No aparece mientras está abierta la ventana flotante de descarga.
  - **Configuración → Avisos:** ventana de progreso sí/no, aviso al terminar sí/no, cerrar el aviso a los 5, 10 o 30 s o dejarlo hasta cerrarlo, notificación de Windows además (sin el aviso propio, la notificación sale igual cuando la app está en segundo plano) y la esquina (abajo o arriba, derecha o izquierda).
  - Con la ventana de progreso desactivada y la app en segundo plano, también se avisa con una notificación al empezar una descarga desde la ventana flotante.
  - Una sola copia: abrir el programa otra vez muestra la ventana de la que ya está abierta.
  - Detalle técnico: con egui, una ventana oculta deja de recibir fotogramas, así que la ventana principal se minimiza (no se oculta) y se le pone el estilo de ventana de herramientas. La ventana flotante es un *viewport* inmediato de egui.
- **Configuración → Datos:** dónde están los datos (con «Abrir carpeta»), **«Borrar todos los datos…»** y «Desinstalar Downloader Pro…» (abre el desinstalador de la instalación; en una copia sin instalar lo explica). «Borrar todos los datos» pregunta antes, detiene las descargas en curso (espera hasta 8 s a que paren) y borra: la lista y el historial, toda la configuración, los componentes de YouTube y sus cachés, las actualizaciones descargadas y las partes de las descargas sin terminar (`.part`, y los trozos de yt-dlp `nombre.f137.mp4.part`, `.ytdl`, `.temp.*`). Nunca toca un archivo terminado. La app sigue abierta como recién instalada (idioma del sistema, ajustes por defecto) y no vuelve a escribir `datos.json` hasta que cambias algo. La carpeta de la extensión no se borra aquí porque el navegador la está usando (la reescribe la app al arrancar); la quita el desinstalador.
- **Diálogos:** Añadir URL (con YouTube), ventana flotante de descarga, ventana de actividad, Configuración (General, Avisos, Conexión, Velocidad, Cola, Datos), Programador, Eliminar, Borrar todos los datos, «¿Cómo funciona?», «Conectar con el navegador» y Acerca de.

### 4.8 Instalador (`installer/`)

Un solo programa hace de instalador y de desinstalador. Se instala **solo para el usuario actual**, así que no pide permisos de administrador (manifiesto `asInvoker`).

**Pasos:** Idioma → Bienvenida → Opciones → Instalación → Listo.

1. **Idioma** (inglés/español). Propone el idioma de Windows o el que ya tengas en Downloader Pro. Al actualizar, el idioma de la app **no se cambia** y la pantalla lo indica.
2. **Bienvenida**: versión, si es una actualización o reparación, que es por usuario y que no está firmado.
3. **Opciones**: carpeta (por defecto `%LOCALAPPDATA%\Programs\Downloader Pro`), espacio necesario, accesos en Inicio y escritorio, **iniciar con Windows en segundo plano** (marcado por defecto), abrir al terminar y preparar la extensión (solo la copia a su carpeta).
4. **Instalación** con progreso real (copia por bloques) y botón Cancelar. Si Downloader Pro está abierto (también en segundo plano), le pide que se cierre (`/quit`) y espera; solo si no se cierra muestra un error. Si algo falla o se cancela, **se deshace todo**: archivos, accesos, `datos.json`, el inicio con Windows y el registro quedan como estaban (al actualizar, vuelve el programa anterior y se vuelve a abrir si lo estaba).
   Al terminar, la app se abre si se marcó «Abrir al terminar»; si no, arranca en segundo plano cuando estaba abierta antes o cuando se activó el inicio con Windows.
5. **Listo**: cómo cargar la extensión, botón para abrir su carpeta y «Abrir Downloader Pro».

El idioma elegido se guarda en `datos.json` **solo si aún no hay uno**. La app lo lee al arrancar.

**Desinstalar:** desde Configuración de Windows → Aplicaciones, o `uninstall.exe`. Se copia a `%TEMP%` para poder borrar su propia carpeta y luego se borra a sí mismo. Cierra la app si está abierta y quita programa, accesos, registro e inicio con Windows. La casilla «Borrar también todos los datos de Downloader Pro» viene **marcada**: borra además la carpeta de datos entera (lista, ajustes, componentes de YouTube y sus cachés, actualizaciones), las partes de las descargas sin terminar (las encuentra en `datos.json` antes de borrarlo) y la carpeta de la extensión. Si la desmarcas, todo eso se queda. Los archivos descargados por completo nunca se tocan. También se abre desde la app: Configuración → Datos → «Desinstalar Downloader Pro…».

**Línea de órdenes** (código de salida: 0 bien, 1 falló y se deshizo, 2 cancelado):

```
Downloader-Pro-Setup.exe --silent [--lang en|es] [--dir <carpeta>] [--no-desktop] [--no-start-menu] [--no-browser] [--no-autostart] [--launch] [--log <archivo>]
uninstall.exe --uninstall [--silent] [--remove-data]
```

`--update` (lo usa el actualizador de la app): mantiene lo que ya había (accesos en Inicio y escritorio, inicio con Windows) en vez de las opciones por defecto.

**Variables solo para pruebas:** `DESCARGADOR_DATA_DIR`, `DESCARGADOR_SETUP_SHORTCUTS_DIR` (accesos en otra carpeta), `DESCARGADOR_SETUP_REG_ROOT` (otra clave bajo `HKCU`, también para el valor de inicio con Windows: `<clave>\Run`), `DESCARGADOR_PAYLOAD` (otro `.exe` como carga útil al compilar), `DESCARGADOR_SETUP_PREVIEW=welcome|options|working|done|failed` y `DESCARGADOR_SETUP_THEME=light|dark` (con `--screenshot`).

---

### 4.9 Actualizaciones y enlaces (`update.rs`)

- El código y los instaladores están en el repositorio público **https://github.com/dotcom350/downloader-pro**.
- **Cómo se publica una versión:**
  1. Subir la versión en `Cargo.toml` e `installer/Cargo.toml`.
  2. Ejecutar `build-installer.ps1` (deja `dist\Downloader-Pro-Setup-<versión>.exe` y `dist\SHA256SUMS.txt`).
  3. Crear una *release* con la etiqueta `v<versión>` y adjuntar esos dos archivos, por ejemplo: `gh release create v1.4.1 dist\Downloader-Pro-Setup-1.4.1.exe dist\SHA256SUMS.txt --notes-file notas.md`.
  4. Las novedades se escriben en dos apartados, `## Español` y `## English`. La app (desde la 1.4.1) muestra solo el del idioma elegido; si las notas no tienen esos títulos, las muestra enteras.
- **Qué hace la app:**
  - 8 s después de arrancar, y luego cada 6 horas, consulta `api.github.com/repos/dotcom350/downloader-pro/releases/latest`. Solo envía un User-Agent genérico (`DownloaderPro-Updater/<versión>`), sin datos de la persona.
  - Si hay una versión mayor, **descarga el instalador sola** en segundo plano y comprueba su SHA-256 con el que publica GitHub (campo `digest` del archivo o `SHA256SUMS.txt`). Si no coincide, lo borra y no lo instala.
  - Después muestra la ventana «Actualización disponible» con las novedades (en el idioma de la app) y los botones «Actualizar ahora», «Más tarde» y «Novedades». Si la app está en segundo plano, la ventana es flotante, en la esquina.
  - «Actualizar ahora» guarda la lista y ejecuta el instalador con `--silent --update`. El instalador cierra la app, la actualiza y la vuelve a abrir: con su ventana si estaba visible, o en segundo plano. Al arrancar, la app avisa «Actualizado a la versión X» (o de que no se pudo instalar) y borra el instalador.
  - Si la copia no se instaló con el instalador, o la versión no publica suma de comprobación, la ventana solo ofrece «Descargar», que abre la página de la versión.
  - «Más tarde» no vuelve a preguntar por esa versión hasta el siguiente arranque.
  - Se desactiva en Configuración → General («Buscar actualizaciones automáticamente»). «Buscar actualizaciones» está en el menú y en Acerca de.
- **Enlaces:** en el menú (☰) y en Acerca de: «Código fuente en GitHub», «Web del autor» (https://1link.fit/portfolio) y «Donar» (https://1link.fit/donate). Se abren en el navegador predeterminado.
- **Variable para pruebas:** `DESCARGADOR_UPDATE_URL=<url>` usa otro servidor en lugar de la API de GitHub. Con ella se probó el ciclo completo en una instalación de prueba: aviso, descarga verificada, «Actualizar ahora», instalación de la 1.3.1 conservando las opciones, la app de nuevo abierta y la limpieza.

### 4.10 Reproductor y visor (`viewer.rs`, `player.rs`)

«Abrir» (en la tarjeta, la tabla, los detalles y la ventana de actividad) abre el archivo terminado en una ventana propia de la app, redimensionable, con «Abrir con otra aplicación» y «Ver en la carpeta». Se desactiva en Configuración → General («Abrir los archivos en el visor de Downloader Pro»); entonces, y para los demás tipos de archivo, se abre con su programa de Windows como antes.

| Tipo | Extensiones | Cómo |
|---|---|---|
| Vídeo | mp4, m4v, mkv, webm, mov, avi, wmv, flv, ts, m2ts, mts, 3gp, mpg, mpeg, ogv, vob | `player.rs` (abajo) |
| Música | mp3, m4a, aac, wav, flac, ogg, oga, opus, wma, aiff, ac3, mka, amr | igual, con una nota grande en lugar de imagen |
| Imagen | png, jpg, jpeg, jfif, gif, webp, bmp, ico, tif, tiff | crate `image`; ajustada a la ventana o con zoom (−, Ajustar, +); más de 8192 px se reduce |
| PDF | pdf | el lector de PDF de Windows (`Windows.Data.Pdf`), en un hilo propio: solo se dibujan las páginas a la vista (y las cercanas), al tamaño mostrado, y se sueltan las lejanas; «Página N de M» y zoom |
| Texto | txt, md, log, json, csv, xml, html, ini, toml, yaml, srt, vtt, código… | tal cual, con letra de ancho fijo y seleccionable; UTF-8, UTF-16 (con BOM) o Windows-1252; hasta 2 MB (avisa si hay más) |
| Word | docx | solo el texto, párrafo a párrafo (de `word/document.xml`), sin formato ni imágenes |

**Reproductor (`player.rs`).** No usa ningún componente nuevo: el mismo **FFmpeg** de YouTube (`ytdlp::ffmpeg_path()`; si falta, lo dice y ofrece abrir con otra aplicación).
- `ffmpeg -i` dice la duración, el tamaño, los fotogramas por segundo y si hay sonido (la carátula de un MP3 no cuenta como vídeo).
- Un FFmpeg escribe la imagen como fotogramas RGBA a ritmo fijo (como mucho 30 por segundo y 1280 x 720); otro, el sonido como muestras de 32 bits a la frecuencia y los canales del altavoz. **cpal** (WASAPI) reproduce el sonido; las muestras que ya sonaron son el reloj, y la imagen lo sigue (sin sonido, un reloj normal). Así imagen y sonido no se separan.
- Saltar a otro momento cierra los dos FFmpeg y los vuelve a abrir desde ahí (`-ss`). Al cerrar la ventana no queda ningún FFmpeg abierto.
- Controles: reproducir/pausa, barra de tiempo (clic o arrastrar), volumen (se recuerda) y silencio, y pantalla completa para el vídeo (los controles y el puntero se esconden a los 2,5 s sin mover el ratón). Teclas: Espacio o K, ← → (5 s), J L (10 s), ↑ ↓ (volumen), M (silencio), F (pantalla completa), Esc (salir de pantalla completa o cerrar). Un clic en el vídeo pausa; doble clic, pantalla completa.

---

## 5. Dependencias principales

| Crate | Para qué |
|---|---|
| `eframe` / `egui` 0.31 | ventana e interfaz (app e instalador) |
| `egui_extras` (svg) | iconos SVG |
| `ureq` 2 | peticiones HTTP/HTTPS |
| `serde`, `serde_json` | guardar datos y leer JSON |
| `chrono` | fechas y programador |
| `image` | gráficos, capturas y el visor de imágenes (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF) |
| `cpal` 0.15 | el sonido del reproductor (WASAPI en Windows, sin DLL extra) |
| `arboard` | portapapeles |
| `zip` | descomprimir FFmpeg |
| `windows` 0.58 | instalador: registro, accesos directos, carpetas conocidas, selector de carpeta. App: icono del área de notificación, inicio con Windows, selector de carpeta y el lector de PDF de Windows (`Windows.Data.Pdf`) para el visor |
| `raw-window-handle` 0.6 | app: el identificador de la ventana principal para sacarla de la barra de tareas |
| `sha2` | comprobar el SHA-256 de las actualizaciones |
| `embed-resource` (compilación) | icono, manifiesto y versión en los `.exe` |

`resvg` se quitó: ya no se dibuja el logo SVG. Componentes que la app descarga por su cuenta solo para YouTube: **yt-dlp**, **FFmpeg** y **Deno** (ver §4.4).

---

## 6. Pruebas

`cargo test --workspace` ejecuta 38 pruebas:

- **App (31):**
  - categorías por extensión y nombres a partir de URL;
  - enlaces copiados;
  - HLS;
  - YouTube: imagen H.264 o VP9 antes que AV1 (y paso de las calidades antiguas al orden nuevo), nombre propio al bajar otra vez un vídeo que ya está en la carpeta, y porcentaje que cuenta imagen y sonido desde el principio;
  - el receptor local (acepta la extensión, rechaza páginas web, devuelve idioma y tema en `/ping`, `/show` y `/quit` solo con la cabecera y sin origen web);
  - la carpeta recordada (`fixed_dir`) para todas las categorías;
  - actualizaciones: comparación de versiones, lectura de la respuesta de GitHub (instalador y SHA-256) y novedades en el idioma de la app;
  - que `en.json` y `es.json` tengan las mismas claves y marcadores, y que toda clave usada en el código exista;
  - formatos de números y fechas por idioma;
  - lectura de ajustes antiguos sin idioma (y que reciben la ventana de progreso y el aviso al terminar);
  - las partes de una descarga sin terminar (propias y de yt-dlp) sin incluir nunca un archivo terminado;
  - «Borrar todos los datos»: borra la carpeta de datos y las partes, y conserva el archivo terminado.
  - el desenfoque del fondo: imagen pequeña y transición suave en un borde blanco y negro;
  - el visor: tipo por extensión, texto en UTF-8/UTF-16/Windows-1252 (y cortado a mitad de una letra), el texto de un Word (párrafos, tabuladores, saltos y signos `&amp;`, `&#233;`) y el formato del tiempo;
  - el reproductor: lectura de lo que dice FFmpeg (vídeo, sonido, duración, carátula de MP3) y el tamaño al que decodifica;
- **Instalador (7):**
  - textos completos en los dos idiomas;
  - códigos de idioma;
  - lectura del idioma de `datos.json`;
  - que una instalación cancelada termine y no deje nada;
  - que el desinstalador encuentre en `datos.json` las partes de las descargas sin terminar y no las terminadas.

Comprobado a mano, con carpetas, accesos y clave de registro de prueba (nunca los reales):

- **Instalación nueva:** archivos, accesos (destino y carpeta de trabajo), registro, idioma en `datos.json` y carpeta de la extensión.
- **Actualización:** un `datos.json` con idioma queda idéntico byte a byte; sin idioma, se añade y el resto no cambia.
- **Fallo provocado a mitad (deshacer):** instalación nueva sin rastro; actualización con el programa anterior, `datos.json` y registro restaurados.
- **Desinstalación:** por el camino real (copia temporal que se borra sola), con y sin `--remove-data`.
- **Segundo plano** (con carpeta de datos y clave `Run` de prueba): arranque con `--background` (ventana minimizada, fuera de la barra de tareas), segunda copia que entrega y se cierra, enlace por `/add` que abre la ventana flotante en la esquina, clic en «Recordar esta carpeta» y «Descargar ahora» (archivo descargado de un servidor local y `fixed_dir` guardado), cerrar la ventana → segundo plano, clic en el icono → ventana, `/show` y `/quit`.
- **Instalador con la app abierta:** instalación silenciosa (valor `Run` escrito, app arrancada en segundo plano), actualización con la app en segundo plano (se cierra y se vuelve a abrir), `--no-autostart` (quita el valor) y desinstalación con la app abierta (se cierra, se quita el valor).
- **Ventana de actividad y `/status`** (copia de prueba con `DESCARGADOR_PORT`, carpeta de datos propia y un servidor local a 400 KB/s, con la app instalada abierta a la vez): la ventana aparece sin bordes abajo a la derecha con nombre, porcentaje, barra, tamaño y velocidad; al terminar pasa a «Descarga terminada» con «Abrir» y «Ver en la carpeta» y se cierra sola a los 10 s; `/status` da el progreso y responde 403 sin la cabecera o con un origen web.
- **YouTube con yt-dlp de verdad** (mismas opciones que la app): el vídeo que se oía sin imagen era AV1 a 480p; con el orden nuevo sale H.264 + AAC a 480p y a 1080p. En una descarga de imagen y sonido por separado, `SIZES` dio los dos tamaños (imagen `160`, sonido `140-5`) con los mismos identificadores que las líneas de progreso, así que el porcentaje sube de 0 a 100 % sin volver atrás.
- **YouTube de principio a fin en la app** (copia de prueba con carpeta de datos y puerto propios; en la carpeta de destino ya estaba el mismo vídeo en AV1 con el mismo nombre; descarga programada con la calidad 144p guardada a la manera de la 1.4.0): la app bajó «Clip (1).mp4» en H.264 + AAC sin tocar el archivo viejo; `/status` dio el tamaño total (imagen + sonido) desde el primer dato y el porcentaje subió de 0 a 100 % sin volver atrás.
- **Visor de verdad** (copia de prueba con carpeta de datos y puerto propios, `DESCARGADOR_OPEN_FILE`): un vídeo H.264 de 20 s con contador y un tono avanza en la ventana al ritmo del sonido (contador del vídeo 3,867 s con el reloj de la app en 0:03, y 6,967 s con 0:06), con 2 FFmpeg abiertos y ninguno al salir; un MP3 suena con su barra de tiempo; un PDF de 3 páginas se ve con acentos, «Página 1 de 3» y zoom; un .docx muestra sus párrafos; una imagen PNG y un .txt se ven bien.
- **Página hostil** (Edge sin ventana, servidor local): CSP estricto (`require-trusted-types-for 'script'; trusted-types 'none'; style-src 'self'`), CSS que intenta romperlo todo (`*` con otra letra, tamaño y color, `[style] { visibility: hidden !important }`, `button, span, div, svg { all: unset !important }`, `html > :not(head):not(body) { display: none !important }`…) y un script que intercepta los clics en `window`, pausa el vídeo al hacer clic, pone `display: none !important` a lo que no es suyo, lo borra y le hace clics falsos. Resultado: el botón y el aviso se ven igual que en una página normal, el clic real llegó a la app (un solo envío, pese a 10 clics falsos), la página no vio ese clic y el vídeo siguió reproduciéndose.
- **Extensión en YouTube de verdad** (Edge sin ventana, perfil temporal, solo esta extensión): el botón aparece debajo del vídeo junto a «Me gusta» y «Compartir» y el reproductor queda sin botón encima; con un `/status` simulado, el botón y el panel muestran el porcentaje, la cola y las terminadas.
- **Capturas:** app, instalador y extensión en claro/oscuro e inglés/español (`docs/screenshots/`). Las de la extensión se hicieron con Edge sin ventana y un sustituto de las API `chrome.*`.

---

## 7. Límites conocidos

- No se pueden bajar vídeos protegidos (cifrados o con DRM) ni vídeos DASH (`.mpd`) fuera de YouTube.
- Los vídeos de YouTube con restricción de edad o privados piden iniciar sesión, y la app no lo hace.
- Las descargas HLS no se reanudan: vuelven a empezar.
- La ventana flotante de descarga y la de actividad son ventanas secundarias de egui: los lectores de pantalla no ven sus controles (la ventana principal sí). «Más opciones» y «Abrir Downloader Pro» llevan a la ventana completa, que sí es accesible.
- Algunos valores del original son estimaciones (tiempo de espera 30 s, 10 reintentos, 1 archivo a la vez en la cola). Ver `MECHANICS.md`.
- **Instalador:**
  - no está firmado, así que Windows puede avisar al abrirlo;
  - es solo por usuario: elegir una carpeta protegida, como `Program Files`, falla y se deshace;
  - `uninstall.exe` es una copia del instalador, carga útil incluida (unos 20 MB).
- **Extensión:**
  - se carga con «Cargar descomprimida» (no está en ninguna tienda);
  - «Igual que la aplicación» solo se actualiza cuando la extensión contacta con la app abierta;
  - el menú del botón sobre los vídeos no se pudo capturar en pruebas automáticas (está en un *shadow DOM* cerrado);
  - el botón de YouTube se coloca en la fila de botones de YouTube (`#top-level-buttons-computed`): si YouTube cambia su página, vuelve a salir el botón sobre el vídeo hasta adaptar la extensión;
  - el progreso solo se ve con la app 1.4 o posterior (las anteriores no tienen `/status`).

---

## 8. Créditos y licencias

- **Licencia del proyecto: MIT** (ver `LICENSE`). Puedes usar, copiar, modificar y distribuir el código, también con fines comerciales, siempre que conserves el aviso de copyright y la licencia.
- Iconos: **Reicon** (https://reicon.dev), licencia MIT. Ver `assets/icons/LICENSE-reicon.txt`.
- Fuente: **Inter**, licencia SIL Open Font License. Ver `assets/fonts/LICENSE-Inter-OFL.txt`.
- yt-dlp, FFmpeg y Deno son proyectos libres independientes. La aplicación solo los descarga cuando tú pulsas «Instalar componentes de YouTube».
- El logo, los gráficos, el código y la extensión son de este proyecto. No se copió código del programa original: se estudió su comportamiento y se reescribió desde cero.

---

## 9. Gráficos (`examples/make_assets.rs`)

```powershell
cargo run --release --example make_assets
```

Genera `assets/brand/` a partir de las imágenes de `assets/png/`:

- **Logos e icono:** `logo-*.png` (16–512 px), `app.ico` y los iconos de la extensión (`extension/icons/logo16/32/48/128.png`), a partir de `Midnight glass download arrow icon.png`.
- **Portada:** `hero.jpg`.
- **Cintas del modo claro:** `ribbon-blue.png` y `ribbon-mint.png`, con el fondo convertido en transparencia.
- **Variantes del modo oscuro:** `ribbon-*-solid.png` (cintas macizas) y `cloud-mint-solid.png` (nube del estado vacío).

La app los incluye con `include_bytes!`; vuelve a compilar tras regenerarlos.
