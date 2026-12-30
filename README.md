<p align="center"><img src="docs/icono.png" width="96" height="96" alt=""></p>

<h1 align="center">InstaTray</h1>

<p align="center">
Copias el enlace de un video y aparece en tu carpeta de Videos.<br>
Para Windows y macOS, desde el área de notificación o la barra de menús.
</p>

<p align="center"><a href="https://github.com/vaoan/InstaTray/releases/latest"><b>Descargar la última versión</b></a></p>

![La ventana de InstaTray: un video bajando, otro en cola, uno listo con su miniatura y dos fallidos, con un aviso que explica cómo arreglar el fallo](docs/ventana.png)

## Qué es

InstaTray vive junto al reloj (Windows) o en la barra de menús (macOS) y mira lo que copias. Cuando copias el
enlace de un video de Instagram, YouTube, TikTok, X, Twitch, Reddit, Facebook, Pixiv u otro de los **30 sitios** que
conoce, o de cualquiera de los **más de mil** que sabe bajar yt-dlp, lo baja en segundo plano y lo guarda como un
mp4 que se abre en cualquier reproductor.

No hay que abrir ninguna ventana, pegar el enlace en una página llena de anuncios ni escribir comandos. Mientras
baja, el ícono se va llenando de color; al terminar, un aviso lo dice y **un clic en el aviso reproduce el video**.

## Para qué sirve

- Guardar los videos que ves para tenerlos sin conexión, sin anuncios, o antes de que los borren.
- Bajar varios de una vez: copia un enlace tras otro y van entrando en una cola.
- Bajar lo que solo ves con tu cuenta (un perfil privado, un post sensible de X), con las cookies de tu navegador.
- Sacar el sonido de un video sin perder calidad.

Úsalo con videos que tengas derecho a guardar. A propósito, InstaTray no baja sitios que re-suben obras ajenas sin
permiso, ni contenido protegido con DRM (Netflix, Spotify…), ni intenta saltarse bloqueos anti-bot.

## Instalar

Todo se descarga de **[Releases](https://github.com/vaoan/InstaTray/releases/latest)**, en la lista *Assets*.
*Source code* es solo el código: no trae los programas.

### Windows 10 y 11

1. Descarga **`InstaTray-Windows.zip`**.
2. Descomprímelo: clic derecho → *Extraer todo*.
3. Doble clic en **`Install InstaTray.cmd`**. Si Windows avisa que el archivo viene de internet o que no está
   firmado, elige *Más información* → *Ejecutar de todas formas*.

El instalador pone con winget lo que falte (Python 3, ffmpeg y deno), instala yt-dlp y gallery-dl en una carpeta
propia de la app, crea el acceso del menú Inicio, pregunta si quieres que InstaTray arranque con Windows y la abre.
El ícono aparece junto al reloj; si no lo ves, está bajo la flecha ^.

Para actualizar, haz lo mismo con el zip nuevo. Para quitarla, abre **`Uninstall InstaTray.cmd`**, que queda en
`%LOCALAPPDATA%\InstaTray`; tus videos se quedan donde están.

### macOS

Para Mac con Apple Silicon (M1 o posterior).

1. Descarga **`InstaTray-macOS.zip`**. Safari lo descomprime solo; si no, doble clic en el zip.
2. Arrastra **`InstaTray.app`** a *Aplicaciones* y ábrela.
3. La primera vez macOS la bloquea, porque no está firmada por Apple: ve a *Ajustes del Sistema → Privacidad y
   seguridad*, baja hasta el aviso de InstaTray y pulsa **Abrir igualmente**.
4. Si no tienes [Homebrew](https://brew.sh), InstaTray ofrece instalarlo y abre la Terminal con el instalador
   oficial, que pide tu contraseña. Después instala sola yt-dlp, gallery-dl, ffmpeg y deno.
5. Cuando macOS pregunte, deja que InstaTray mande notificaciones y lea la carpeta Descargas (ahí busca tus cookies).

Aparece una flecha de descarga en la barra de menús, y ninguna ventana: es lo normal.

### Desde el código

Solo hace falta para cambiar algo. Está explicado en [Compilar](#compilar).

## Cómo se usa

1. Copia el enlace de un video: *Compartir → Copiar enlace* en la app, o la dirección en el navegador.
2. Espera. El ícono muestra el porcentaje y, al terminar, sale el aviso **«Descarga lista»**. Haz clic en él para
   verlo.
3. El video queda en **`Documentos/Videos`** (en Windows, `Videos\InstaTray`). La carpeta se cambia en Ajustes.

Para ver la lista, buscar, reintentar o borrar, abre el menú del ícono → **Mostrar ventana**.

**Videos que piden sesión.** YouTube e Instagram casi siempre la piden, y otros sitios con los posts privados. Con la
sesión abierta en tu navegador, exporta las cookies de ese sitio a un archivo `.txt` (por ejemplo con la extensión
«Get cookies.txt LOCALLY») y guárdalo en **Descargas** con el nombre del sitio en el nombre del archivo, como
`www.instagram.com_cookies.txt`. InstaTray lo encuentra solo y a la herramienta de descarga le pasa únicamente las
cookies de ese sitio. Si faltan, la ventana lo dice con un aviso rojo y el botón **Ver cookies**.

## Cómo funciona

```mermaid
flowchart LR
    A[Copias un enlace] --> B{¿Es un video?}
    B -->|"uno de los 30 sitios"| C[Cola]
    B -->|"otro sitio: se lo pregunta a yt-dlp"| C
    B -->|"perfil, canal o directo"| X[Se ignora]
    C --> D["yt-dlp o gallery-dl, con tus cookies de ese sitio"]
    D -->|"fallo pasajero: lo reintenta"| C
    D --> E[mp4 en tu carpeta]
    E --> F["Aviso: un clic lo reproduce"]
```

- **Reconoce el enlace.** Solo toma enlaces de *un* video o post; los perfiles, canales, listas y directos se ignoran
  para no bajar cientos de videos ni grabar sin fin. Un enlace que ya bajaste no se vuelve a bajar solo.
- **Lo baja con la herramienta adecuada.** [yt-dlp](https://github.com/yt-dlp/yt-dlp) para los sitios de video y
  [gallery-dl](https://github.com/mikf/gallery-dl) para las plataformas donde los artistas publican su trabajo
  (Pixiv, FANBOX, Fantia, DeviantArt…). ffmpeg une el video y el audio y deja todo en **mp4 H.264 + AAC**, que se
  abre en QuickTime y en cualquier reproductor.
- **Se arregla sola lo que puede.** Los fallos pasajeros (la red, el servidor) se reintentan en silencio; los que solo
  tú puedes arreglar (faltan cookies, el disco está lleno) dan un aviso que dice qué hacer. Instala lo que le falte y
  actualiza sus herramientas una vez por semana.
- **Casi no se nota.** Son dos programas: el *fondo*, siempre abierto (el ícono, el portapapeles, la cola y las
  descargas), que en reposo usa unos 5,5 MB de memoria y nada de CPU, y la *ventana*, que solo se carga cuando la
  pides y al cerrarla devuelve toda su memoria. Los dos están escritos en Rust; la ventana usa
  [Slint](https://slint.dev).

## Un proyecto personal, libre para cualquiera

InstaTray es un proyecto personal de [vaoan](https://github.com/vaoan), hecho primero para uso propio y compartido
tal cual: sin garantías y sin soporte prometido.

Tiene licencia [BSD Zero Clause](LICENSE): **puedes usarlo, copiarlo, modificarlo y repartirlo**, con o sin fines
comerciales, sin pedir permiso y sin tener que citar a nadie. Haz un fork y cámbialo a tu gusto. Si arreglas algo, un
pull request es bienvenido, y los issues se leen cuando hay tiempo. El motor de descargas también se puede usar
solo, como biblioteca de Java ([El motor como biblioteca](#el-motor-como-biblioteca)).

---

## Referencia

Todo lo demás, en detalle:
[Uso en detalle](#uso-en-detalle) ·
[La ventana](#la-ventana) ·
[Ajustes](#ajustes) ·
[Sitios soportados](#sitios-soportados) ·
[Ícono](#ícono) ·
[Windows](#windows) ·
[Fondo e interfaz](#fondo-e-interfaz) ·
[Consumo](#consumo) ·
[Archivos del programa](#archivos-del-programa) ·
[Requisitos](#requisitos-se-instalan-solos) ·
[Arrancar al iniciar sesión](#arrancar-al-iniciar-sesión) ·
[Problemas conocidos](#problemas-conocidos-y-soluciones) ·
[Compilar](#compilar) ·
[Estructura](#estructura) ·
[El motor como biblioteca](#el-motor-como-biblioteca) ·
[Pruebas hechas](#pruebas-hechas)

## Uso en detalle

- **Ventana:** una sola, con todas las descargas (ver [La ventana](#la-ventana)). Se abre desde el menú de la esfera (*Mostrar ventana*), o con doble clic en la app cuando ya está abierta (no abre otra copia). Nunca se abre sola.
- **Botón *Descargar*:** baja lo que tengas copiado. Si no hay un enlace copiado, abre un cuadro para pegar uno (también con **⌘L**) y aceptar. Es como copiarlo, pero también vuelve a bajar lo ya descargado y prueba el extractor genérico (video embebido) aunque esa opción esté apagada. Si no encuentra un video compatible, el cuadro lo dice y el texto se queda ahí para corregirlo.
- **Enlaces que no se bajan solos:** copiar algo que ya bajaste no lo descarga de nuevo, y lo que ya estaba copiado al abrir InstaTray tampoco se baja. Sin notificaciones: al abrir la ventana, un aviso debajo de los filtros lo dice («Ya lo habías descargado», con el icono de la red y el título del video que ya tienes) y ofrece *Bajar de nuevo* o *Descargar*; la ✕ lo descarta. Si los archivos siguen en la carpeta no se reemplazan y la fila dice "Ya estaba en la carpeta". Bajar un enlace otra vez reemplaza su fila anterior.
- **Menú de la esfera:** una línea de estado (qué se está bajando, qué falló o «Listo — copia un enlace de video»); *Vigilar portapapeles*, *Avisar si una descarga falla*, *Descargar enlace
  copiado ahora*, *Mostrar ventana*, *Cerrar interfaz*; *Abrir carpeta de videos*, *Ver registro*; *Salir del todo*. Lo demás (subcarpetas,
  video embebido, pausa) está en Ajustes o en la ventana.
- **Cerrar la ventana** (botón rojo o ⌘W) no cierra el programa: apaga la interfaz por completo (su memoria vuelve al
  sistema) y todo lo demás sigue igual, como *Cerrar interfaz* en el menú. *Mostrar ventana* la vuelve a abrir en un
  par de segundos. Con *Cargar también la ventana* encendido, cerrarla solo la esconde, para que vuelva al instante.
  *Salir del todo* apaga las dos partes (ver "Fondo e interfaz").

## La ventana

Una sola ventana con todo: arriba, en una barra, los filtros con **Descargar** y **Ajustes** (⚙) a su derecha; en el medio, una fila por
descarga; abajo, una línea con el estado y las acciones. Tiene estilo **Liquid Glass** de macOS 26: barras
esmeriladas, botones y filtros en forma de píldora con un borde de luz, el azul de acento del sistema y filas con
selección redondeada. Sigue el **modo claro u oscuro** de macOS y cambia sola si cambias de modo con la ventana
abierta; en Ajustes → *Tema* puedes dejarla siempre clara o siempre oscura. Las barras de progreso son finas, en degradado celeste→azul, con un destello suave que las recorre, y mientras
todavía no se sabe el avance («preparando…») un bloque de brillo va y viene. La animación solo corre con la ventana
abierta y una descarga en curso.

**Miniaturas:** cada descarga terminada muestra la imagen de su video, con la baldosa de su red social en una esquina
(Ajustes → *Miniaturas* también deja la baldosa y luego la imagen, o solo la baldosa). Las filas sin archivo (en
cola, fallidas, borradas) muestran la baldosa.

**Filtros:** *Todas*, *Descargando*, *En cola*, *Listas* y *Fallidas*, cada uno con su número (con la búsqueda
aplicada). Las canceladas cuentan como fallidas.

**Buscar:** el campo debajo de los filtros entiende palabras normales y las combina:
- palabras del título, del autor, del enlace, del nombre del archivo o del motivo de un fallo (sin importar tildes ni mayúsculas);
- el nombre de una red social (`youtube`, `tiktok`, `twitter`…); varias juntas valen como «o»;
- `@nombre`: videos de un autor cuyo nombre lo contenga (`@"dos palabras"` con espacios); varios valen como «o»;
- una fecha de descarga: `hoy`, `ayer`, `semana` (7 días), `mes` (30), `año` (365), también en inglés;
- `borrados`: descargas cuyo video ya no está en la carpeta;
- `-palabra` para quitar las que la tienen, y `"frase exacta"` entre comillas.

Debajo, una línea gris dice lo que entendió y cuántas quedan («YouTube · hoy · «pan» — 3 de 120»). La búsqueda la
hace el fondo; la ventana solo muestra el resultado. *Reintentar todas* y *Quitar todas* actúan solo sobre lo que se
ve.

**Sitio y autor:** junto al campo hay dos menús, *Todos los sitios* y *Todos los autores*. Muestran solo los sitios
y autores que hay en tu lista, con cuántas descargas tiene cada uno (los más frecuentes primero; hasta 50 autores,
los demás se buscan con `@nombre`). Cada menú cuenta con el otro aplicado: si eliges X, el de autores muestra solo
autores de X. Se combinan con la búsqueda y con los filtros de arriba, y vuelven a *Todos* al cerrar la ventana.

**Orden:** el menú junto al campo ordena las terminadas por *Descargadas hace poco*, *Descargadas hace más* (la fecha
en que terminó de bajar; las fallidas, y las bajadas con versiones anteriores a la 2.2, por cuándo se pidieron),
*Publicadas hace poco*, *Publicadas hace más*, *Título (A–Z)* o *Más pesadas*. Lo que baja y lo que espera se queda arriba, en el orden de la
cola. El orden elegido se recuerda.

**Fecha de publicación y autor:** cuándo el sitio publicó el video y quién lo subió (el nombre que da el sitio: en X
el nombre visible, en YouTube el canal). Se guardan al bajarlo, y para las descargas anteriores el fondo los pregunta
al sitio, de una en una y solo cuando no hay nada bajando. Si el sitio no contesta (sin red, sin sesión), se vuelve a
intentar al siguiente arranque; los sitios de gallery-dl no los tienen. La fila los muestra: «publicado 20/12/2026
por horse dentist».

**Cada fila:** la esfera del color del sitio, el **título del video** (o el enlace si todavía no se conoce), una
línea gris con el estado y, mientras baja, una barra de progreso. A la derecha, siempre en la misma columna, sus
botones (el azul es el principal). Para que la ventana no se llene de azul, el botón principal de cada fila es azul
claro (texto azul sobre un fondo suave); solo el de la fila seleccionada se pone azul fuerte, porque es el que pulsa
**Enter**. El único azul fuerte siempre visible es **Descargar**:

| Estado | Botones | Línea gris |
|---|---|---|
| Descargando | *Abrir página* · ✕ (cancelar) | sitio · 45 % · velocidad · quedan 0:12 |
| En cola | *Poner primero* · *Abrir página* · ✕ (quitar) | sitio · en cola (2.º), o «reintento en 20 s» |
| Lista | *Ver* · *Mostrar en Finder* · 🗑 (borra el archivo) | ✓ Listo · hace 5 min · 12.0 MB · publicado 20/12/2026 por horse dentist |
| Lista sin archivo de video | *Abrir página* · *Reintentar* · 🗑 | ✓ Listo |
| Lista, pero el video ya no está (lo moviste o borraste) | *Abrir página* · *Reintentar* · 🗑 | ✕ El video ya no está en la carpeta (en rojo, como una fallida). Se revisa cada 3 s mientras la ventana está abierta |
| Fallida o cancelada | *Abrir página* · *Reintentar* · 🗑 | ✕ motivo del fallo |
| Fallida porque el sitio pide sesión | *Ver cookies* (abre Ajustes → Cookies) · *Reintentar* · 🗑 | ✕ «Instagram pide sesión: exporta cookies nuevas…» |

Todas las filas llenan las mismas cuatro columnas (⋯, ícono, azul y normal), así que los botones forman una cuadrícula
pareja que termina justo en el borde de la ventana; la que está bajando no
tiene botón azul. Las dos primeras columnas son solo un ícono (al pasar el mouse dicen qué hacen): **⋯** abre
*Acciones*; ✕ saca de la cola.
**Avisos importantes:** cuando una descarga falla por algo que solo tú puedes arreglar (el sitio pide sesión, falta
una herramienta, el disco está lleno, Pixiv pide conectar la cuenta), arriba de la lista aparece un aviso en rojo
con lo que pasó, **qué hacer**, paso a paso, y el botón que lo arregla (*Ver cookies*, *Abrir Ajustes* o
*Reintentar*, que reintenta todas las descargas con ese mismo problema). Si varias descargas tienen el mismo
problema, se avisa una sola vez. La ✕ lo oculta para esas descargas; si otra falla, vuelve a aparecer. Los fallos
pasajeros (la red, el sitio) no dan aviso: se reintentan solos y quedan en su fila.
Además, al pasar el mouse por una fila fallida se ve el motivo completo y qué hacer, y lo mismo aparece en
*Acciones*.
Con la lista vacía (filtro *Todas*, sin búsqueda) la ventana dice qué hacer y ofrece **Pegar enlace**, que abre el
cuadro para pegarlo; con el portapapeles en pausa no dice «cópialo», porque copiar no haría nada. Si está vacía por
un filtro (otro botón de arriba, una búsqueda o los menús de sitio y autor), ofrece **Limpiar filtros**, que vuelve a
*Todas* y lo muestra todo (el orden se queda). La 🗑 de una descarga terminada va en dos pasos, y cada uno pregunta antes:
1. Si el video sigue en la carpeta, **borra el archivo** para siempre (no va a la Papelera; Enter = No). La fila
   se queda, como «El video ya no está en la carpeta».
2. Otro clic en la 🗑 (o en una fallida o cancelada) **la quita de la lista** (Enter = Sí; no borra nada).

**Acciones** (⋯ en cada fila, o clic derecho → *Acciones…*): una ventana con el estilo de Ajustes que muestra
- **Problema** (solo si la descarga falló o el video ya no está): el motivo completo, qué hacer y el botón que lo
  arregla: *Ver cookies* (abre Ajustes → Cookies) cuando el sitio pide sesión, o *Reintentar*.
- **Video:** *Ver* lo abre y *Mostrar en Finder* lo señala. Debajo, el **enlace** de donde se bajó y *Copiar enlace* (no dispara otra descarga).
- **Archivo:** si sigue en la ruta donde se bajó (o si ya no está) y la ruta. **Borrar archivo** lo borra para
  siempre (no va a la Papelera) pero deja la descarga en la lista, que pasa a mostrarse como «El video ya no está
  en la carpeta» con *Reintentar*. Es lo mismo que el primer clic en la 🗑 de la fila. Pide
  confirmación (Enter = No) y borra también el enlace de *Ver*, para que el espacio se libere de verdad.
- **Sonido:** *Extraer* guarda solo el sonido junto al video (`video.mp4` → `video.m4a`), con **la misma calidad
  con que se bajó** y en el archivo más pequeño que la conserva:
  - Si el sonido ya viene comprimido (AAC, Opus, MP3…: casi siempre), se **copia tal cual**, sin recomprimir. Es
    idéntico al del video; cualquier codificador lo haría peor (con pérdida) o varias veces más grande (sin pérdida).
  - Si viene sin pérdida (PCM, FLAC, ALAC…), se codifica con **todos los codificadores sin pérdida** de ffmpeg
    (FLAC, ALAC, TTA, WavPack) y se queda **el archivo más pequeño**.
  - No sobrescribe: si el audio ya está en la carpeta, lo dice y un segundo clic lo muestra.
- **Calidad:** la del archivo (leída del video con ffprobe), la que da Ajustes a esa red (la propia o la general) y
  la que se bajaría hoy (yt-dlp le pregunta al sitio sin bajar nada; tarda unos segundos).
- **Borrar y volver a bajar:** solo se activa si el archivo **está** y su calidad **es distinta** de la que se
  bajaría hoy. Pide confirmación, borra el archivo y lo pone en la cola con la calidad de Ajustes. En redes de
  gallery-dl no aplica (siempre bajan el original).

- **Doble clic** o **Enter** = botón azul. **⌫** quita de la lista las seleccionadas (nunca la que está bajando;
  pregunta antes).
  **Clic derecho**: las mismas acciones (y *Abrir página* si ningún botón la tiene), *Copiar enlace* (no dispara
  otra descarga) y *Detalles*. Si el título o la línea gris no caben y terminan en «…», al dejar el mouse encima se
  ven enteros.
- *Ver* abre el video; si lo moviste o borraste, lo avisa y abre la carpeta. En macOS, QuickTime no puede leer
  videos de Documentos cuando los abre otra app (decía «no es compatible»): *Ver* crea un enlace duro del video en
  la carpeta oculta `~/Películas/.InstaTray-play` (el mismo archivo con otro nombre, no ocupa espacio) y lo abre
  desde ahí. Los enlaces se borran al abrir el siguiente; el video original no se toca. *Abrir página* abre el enlace, o la
  página de origen si el video salió de un HTML copiado.
- ✕ (*Cancelar*) en una descarga en curso borra sus archivos a medio bajar (`.part`). ✕ (*Quitar*) saca de la cola una que
  espera, sin dejarla en Fallidas.
- *Quitar todas* / *Borrar todas* (abajo) y ⌫ solo sacan filas de la lista: nunca borran videos. Solo el primer
  clic en la 🗑 de una fila con video (o *Borrar archivo* en Acciones) borra el archivo, y siempre pregunta.

**Línea de abajo:** a la izquierda, un interruptor **Vigilar portapapeles** (azul = vigilando; apagado = «Portapapeles
en pausa», igual que en el menú de la esfera y en Ajustes) y la carpeta de videos (clic para abrirla). A la derecha, según el filtro:
- *Todas*: *Pausar* (lo que se está bajando termina, pero no empieza nada nuevo).
- *Descargando* / *En cola*: *Pausar* y *Cancelar todas* (cancela la actual y quita las que esperan; pregunta antes).
- *Fallidas*: *Reintentar todas* y *Borrar todas* (pregunta antes).
- *Listas*: *Quitar todas de la lista* (pregunta antes; los videos se quedan en la carpeta).
- Siempre: **Detalles**, un panel plegable con la salida de yt-dlp de la fila seleccionada, en vivo mientras baja,
  y los botones *Copiar* y *Cerrar* (lo mismo que volver a pulsar *Detalles*). Recuerda si lo dejaste abierto.

**Teclado y accesibilidad** (todo se puede hacer sin ratón; en Windows, Ctrl donde dice ⌘):
- **Tab** / **⇧Tab** recorren los controles con un anillo azul alrededor del que tiene el foco (solo con el teclado:
  un clic no lo muestra). **Espacio** o **Enter** pulsan botones e interruptores.
- Menús desplegables: **Espacio**, **Enter** o **↓** los abren; **↑ ↓ Inicio Fin** se mueven, **Enter** elige,
  **Esc** cierra y deja el foco donde estaba.
- Filtros: son una sola parada de Tab, **← →** cambian de filtro; **⌘1…⌘5** van directo a cada uno.
- Lista: **↑ ↓** (con **⇧** amplían la selección), **Inicio** / **Fin**, **⌘A** todas, **Enter** = botón azul,
  **⌫** / **Supr** = quitar (pregunta antes); **tecla de menú**, **⇧F10** o **⌘Enter** abren el menú de la fila.
- **⌘F** va al buscador, **⌘L** abre el cuadro para pegar un enlace, **⌘,** abre Ajustes, **⌘W** cierra.
- Preguntas: **Enter** = el botón azul, **Esc** = No, **Tab** pasa entre No y Sí (sin salir de la pregunta).
- Ajustes: **⌘1…⌘3** o **Ctrl+Tab** cambian de pestaña (o **← →** sobre las pestañas); la página se desplaza sola
  hasta el control que recibe el foco. Ajustes y Acciones se cierran con **Esc** o **⌘W**.
- VoiceOver (macOS) y Narrador (Windows) leen cada control con su nombre, su ayuda y su estado (interruptores,
  menús, filtros, filas con su estado, barra de progreso). Solo se arma cuando un lector de pantalla lo pide.
- Contraste AA de WCAG en textos y bordes, claro y oscuro (comprobado en las pruebas). Con **Reducir movimiento**
  (macOS) o sin **efectos de animación** (Windows) las barras de progreso no se animan.

Si cierras el programa con descargas pendientes, **las retoma al volver a abrirlo**. Guarda las últimas 200
descargas (con su título); la salida de yt-dlp solo se conserva durante la sesión.

## Ajustes

Botón **Ajustes** de la ventana (o ⌘,). Los cambios se aplican al momento. Está ordenada como los Ajustes del
Sistema de macOS: una tarjeta redondeada por sección y una fila por opción, con su nombre y una ayuda gris a la
izquierda y el control a la derecha (interruptor, menú o botón), todos en la misma columna. Tiene tres pestañas:
*General*, *Calidad* y *Cookies*. Si la pantalla es baja, la ventana no crece más que ella y su contenido se
desplaza con una barra fina. Ajustes y Acciones son ventanas aparte (no bloquean la principal); hay una de cada una y
volver a pedirla la trae al frente.

**Acerca de** (última tarjeta de *General*): muestra el sello «Made with Slint» de la biblioteca con la que está hecha la
ventana; su licencia gratuita pide mostrarlo. El logo sigue el modo claro u oscuro del sistema, no el *Tema* de
InstaTray.

Todas se guardan en `~/Library/Application Support/InstaTray/settings.properties`.

| Opción | Por defecto | Qué hace |
|---|---|---|
| Tema (*Apariencia*) | Sistema | *Claro*, *Oscuro* o *Sistema* (sigue el modo de macOS o Windows) |
| Miniaturas (*Apariencia*) | Miniatura | La imagen de cada video descargado en la lista, la misma que muestra Finder (Quick Look; en Windows, un cuadro del video sacado con ffmpeg). *Miniatura*: la imagen con una baldosa pequeña del sitio en la esquina; *Sitio y miniatura*: la baldosa y luego la imagen; *Solo el sitio*: solo la baldosa, como antes. Se piden solo con la ventana abierta y solo las de las filas que se ven; se guardan en la carpeta de estado (`thumbs/`, unas 400 como mucho), así que con la ventana cerrada InstaTray no gasta nada más |
| Idioma (*Apariencia*) | Sistema | *Español*, *English* o *Sistema* (el primer idioma preferido del sistema: español si es español, si no inglés). Cambia la ventana (también lo que dice cada descarga), Ajustes, el menú y los avisos al momento |
| Vigilar portapapeles | sí | Pausa o reanuda la detección automática de enlaces |
| Avisar cuando termine una descarga | sí | Notificación «Descarga lista» con el título del video; **un clic en ella lo abre en el reproductor**, igual que *Ver*. En macOS la primera vez el sistema pregunta si InstaTray puede mandar notificaciones (Ajustes del Sistema → Notificaciones → InstaTray); si dices que no, sale un aviso sin clic. En Windows es el globo del ícono |
| Avisar si una descarga falla | sí | Notificación cuando algo falla definitivamente (los fallos pasajeros se reintentan en silencio); un clic en ella abre la ventana |
| Carpeta de videos (*Cambiar…*) | `Documentos/Videos` | Selector de carpetas nativo del sistema |
| Una subcarpeta por red social | no | `Videos/Instagram`, `Videos/YouTube`, `Videos/X`, `Videos/Twitch` |
| Descarga rápida | sí | Baja en paralelo (8 a la vez) los pedazos de los videos que vienen en pedazos: Twitch, Kick, videos largos. En un VOD de Twitch fue ~60 % más rápido. En videos de un solo archivo (Instagram, TikTok) no cambia nada. Apágala si algún sitio empieza a fallar por demasiadas conexiones. Al cancelar se borran también los pedazos sueltos (`….part-Frag12`), para que un reintento en otra calidad no los mezcle |
| Buscar video embebido en otras páginas | no | Las páginas que ningún extractor conoce pasan al extractor genérico de yt-dlp (ver "Video embebido") |
| Abrir al iniciar sesión (*Inicio*) | según el instalador | Hace que el sistema abra InstaTray al iniciar sesión (ver "Arrancar al iniciar sesión"). Si el inicio automático apunta a **otra copia** de la app, la fila lo dice y un clic lo cambia a esta |
| Cargar también la ventana (*Inicio*) | apagado | Al arrancar, el fondo abre también la interfaz escondida para que la ventana salga al instante (unos 10 MB más). Apagado: solo arranca el fondo y la ventana tarda un poco más la primera vez |
| Reintentos automáticos | 2 (0–5) | Si falla por algo temporal, reintenta en silencio |
| Espera entre reintentos | 30 s (10 s, 30 s, 1 min, 5 min) | Crece en cada intento: 1×, 2×, 3×… |
| Calidad predeterminada (*Calidad*) | Máxima | Resolución más alta que se baja: *Máxima*, 2160p (4K), 1440p, 1080p, 720p, 480p o 360p |
| Calidad por red social (*Calidad*) | Predeterminada | Cada red puede tener su propia calidad; *Predeterminada (…)* sigue a la general |

**Calidad:** es un tope, no una exigencia. Se baja la mejor versión que no pase de esa resolución (H.264 primero, para
QuickTime); si el video no tiene ninguna tan baja, se baja igual con la que haya. Solo aplica a los sitios que bajan
con yt-dlp: los de gallery-dl (Pixiv, FANBOX, Fantia…) siempre bajan el archivo original.

**Limpiar residuos** (*Mantenimiento*): busca lo que las descargas dejan solo mientras trabajan y que quedó suelto
(una descarga cortada, la app cerrada a la fuerza): archivos `.part`, `.ytdl`, `.temp.mp4`, pedazos `.part-Frag…` en la
carpeta de videos (y sus subcarpetas por red), copias temporales de cookies y los enlaces de *Ver* en
`~/Películas/.InstaTray-play`. Primero dice cuántos archivos y cuánto espacio son; al confirmar (Enter = No) los borra
para siempre. Nunca toca videos terminados ni lo que está bajando en ese momento.

**Requisitos:** muestra «Todo instalado ✓» o qué falta (yt-dlp, gallery-dl, ffmpeg, deno). El botón **Instalar o
actualizar** instala lo que falte con Homebrew y actualiza los cuatro. La cola sigue mientras se baja la actualización y
solo espera el momento de reemplazar los archivos (y a que termine la descarga en curso). **Si no hay Homebrew, también lo instala**: baja el instalador oficial (`Homebrew.pkg`
de su página de GitHub) y macOS pide tu contraseña de administrador en su ventanita de siempre, sin Terminal. Solo si
eso falla abre el instalador clásico en Terminal.

**Qué se reintenta y qué no:**
- **Sí se reintenta:** errores de red, límite de peticiones y errores del servidor.
- **X sin cookies:** a un visitante sin sesión, X le esconde el video de los posts marcados como sensibles y yt-dlp
  dice que el post «no tiene video». Sin cookies de X eso se muestra como «X pide sesión: exporta cookies nuevas…»,
  no como «Ese post no tiene video».
- **No se reintenta**, porque no se arreglaría: transmisión en vivo, post sin video, disco lleno (también cuando la herramienta no lo dice: si al fallar queda menos espacio libre que el archivo, o menos de 512 MB, cuenta como disco lleno), falta de sesión (cookies), sitio que bloquea descargas automáticas (desafío anti-bot de Cloudflare), yt-dlp no instalado y yt-dlp sin su componente para YouTube (el aviso dice «pulsa "Instalar o actualizar" en Ajustes»: eso lo instala).

## Sitios soportados

Solo se reconocen enlaces de **un video o post**. Los perfiles, canales, listas y páginas en vivo se
ignoran a propósito, para no bajar cientos de videos ni quedarse grabando sin fin. Las cookies se buscan en
Descargas con un nombre que mencione el sitio (como las exporta la extensión: `www.tiktok.com_cookies.txt`).

| Sitio | Enlaces que reconoce | ¿Necesita cookies? |
|---|---|---|
| Instagram | `/reel/…`, `/reels/…`, `/p/…`, `/tv/…`, con usuario delante; enlaces de *Compartir* `/share/…`; mirrors `kkinstagram` / `ddinstagram` / `iginstagram` | Sí, casi siempre |
| YouTube | `watch?v=`, `/shorts/`, `/live/` (ya terminado), `youtu.be/` | Sí: sin cookies YouTube responde "confirma que no eres un bot" |
| TikTok | `tiktok.com/@usuario/video/…`, `vm.tiktok.com/…`, `vt.tiktok.com/…`, `tiktok.com/t/…` | No, para videos públicos |
| X / Twitter | `x.com/…/status/…`, `twitter.com/…`; mirrors `fxtwitter` / `vxtwitter` / `fixupx` | Recomendado |
| Twitch | clips (`clips.twitch.tv/…`, `/canal/clip/…`) y transmisiones pasadas (`/videos/…`) | No |
| Reddit | `reddit.com/r/…/comments/…`, enlaces para compartir `/r/…/s/…`, `redd.it/…`, `v.redd.it/…` | **Sí**: Reddit ahora pide sesión |
| Facebook | `watch/?v=`, `/reel/…`, `/página/videos/…`, `/share/v/…`, `/share/r/…`, `fb.watch/…` | Sí, normalmente |
| Pinterest | `pinterest.*/pin/…` (cualquier país), `pin.it/…` | No |
| Bluesky | `bsky.app/profile/…/post/…` | No |
| Kick | clips (`/canal/clips/clip_…` o `?clip=clip_…`) y videos pasados | No |
| Vimeo | `vimeo.com/123…`, con hash privado, `player.vimeo.com/video/…` | Solo los privados |
| Dailymotion | `dailymotion.com/video/…`, `dai.ly/…` | No |
| Rumble | `rumble.com/v…-titulo.html`, `/embed/v…` | No |
| Streamable | `streamable.com/abc12` | No |
| Imgur | posts, `/gallery/…`, `/a/…`, `i.imgur.com/….mp4` | No |
| 9GAG | `9gag.com/gag/…` | No |
| Tumblr | `blog.tumblr.com/post/…`, `tumblr.com/blog/…` | No, para posts públicos |
| LinkedIn | `linkedin.com/posts/…-activity-…` | Sí |
| Snapchat | `snapchat.com/spotlight/…` (solo Spotlight públicos) | No |
| Bilibili | `bilibili.com/video/BV…` o `av…`, `b23.tv/…` | No, para calidad normal |
| Newgrounds | `newgrounds.com/portal/view/…` | No |
| Iwara | `iwara.tv/video/…` | Para contenido restringido |
| Patreon | `patreon.com/posts/…` | Solo lo que tu cuenta puede ver (públicos o creadores que apoyas) |
| Weibo | `weibo.com/usuario/post`, `m.weibo.cn/detail/…` | No |
| **Pixiv** · gallery-dl | `pixiv.net/artworks/…` (también `/en/`, `/i/…`, `member_illust.php?illust_id=`) | Conexión única (se abre sola la primera vez) |
| **pixiv FANBOX** · gallery-dl | `creador.fanbox.cc/posts/…`, `fanbox.cc/@creador/posts/…` | Sí, y solo lo que tu cuenta puede ver |
| **Fantia** · gallery-dl | `fantia.jp/posts/…` | Sí, y solo lo que tu cuenta puede ver |
| **DeviantArt** · gallery-dl | `deviantart.com/artista/art/…-123456789` | No, para obras públicas |
| **Misskey** · gallery-dl | `misskey.io/notes/…` | No |
| **Mastodon** · gallery-dl | `mastodon.social/@usuario/…`, `pawoo.net/@usuario/…` | No |

**Dos motores:**
- **yt-dlp** baja los sitios de video.
- **gallery-dl** baja los sitios donde los artistas publican su propio trabajo. De cada post se queda solo con los **videos y animaciones** (mp4, webm, mov, gif y ugoira de Pixiv) y salta las imágenes. Si un post solo tiene imágenes, dice "Ese post no tiene video ni animación".

**Cualquier otro sitio ("Otros sitios"):**
- Si copias un enlace que no es de los 30 sitios, InstaTray **le pregunta a yt-dlp** si sabe bajarlo (tarda ~1 s, solo la primera vez por enlace). Se acepta si yt-dlp tiene un extractor que funciona y que devuelve **un video**, no una lista: los enlaces de canales, perfiles, listas, temporadas o búsquedas se ignoran.
- Si yt-dlp no lo toma, le pregunta a **gallery-dl**, pero solo para **posts sueltos de plataformas donde los creadores publican su propio trabajo**: ArtStation, Boosty, Cara, Ci-en, Fansly, Flickr, Foriio, Fur Affinity, Inkbunny, Itaku, Lofter, Pexels, Pillowfort, Plurk, Poipiku, Postype, Skeb, SmugMug, SoFurry, SubscribeStar, VK, VSCO, Weasyl, Xfolio y 500px.
- Los enlaces de los 30 sitios que no sean un video (perfiles, canales, directos) siguen ignorados: no pasan a "Otros sitios".
- En la cola y el historial aparece el nombre que le da la librería (`Niconico`, `Soundcloud`, `Artstation`…). Con subcarpetas, todo va a `Otros sitios/`.
- Si un enlace devuelve varios videos (un álbum, un episodio en partes), baja como máximo **10**.
- **Cookies:** usa el `*cookie*.txt` más nuevo de Descargas cuyo nombre mencione el sitio (p. ej. `nicovideo.jp_cookies.txt`), o una exportación general que tenga cookies de ese dominio. Solo se le pasan las de ese dominio.
- Si el sitio solo tiene audio (SoundCloud, Bandcamp), se guarda igual como mp4 de solo audio.
- Que yt-dlp tenga un extractor no garantiza que funcione: algunos están rotos hasta que yt-dlp los arregla (se actualiza solo cada semana).

**Páginas con video embebido ("Video embebido", opcional, apagado por defecto):**
- Se activa con **Buscar video embebido en otras páginas** (Ajustes). Para una página suelta no hace falta activarlo: basta copiarla y pulsar *Descargar* en la ventana, o usar *Descargar enlace copiado ahora* del menú de la esfera. Sirve para estudiar cómo se bajan de forma genérica los videos puestos dentro de una página cualquiera (blogs, noticias, documentación).
- Si ningún extractor conoce la página, la recibe el **extractor genérico de yt-dlp**, que busca en el HTML: etiquetas `<video>`/`<source>`, manifiestos **HLS** (`.m3u8`) y **DASH** (`.mpd`), metadatos `og:video` y reproductores embebidos conocidos (Vimeo, YouTube, JW Player, Brightcove…). Un enlace directo a `.mp4` o `.m3u8` también sirve.
- En **Detalles** se ve lo que encontró y cómo lo bajó, por ejemplo: `Encontrado por HTML5MediaEmbed: formato 1, archivo directo por HTTP, …` o `… HLS (fragmentos .ts/.m4s), 1920x1080, 700 MB`, seguido del origen y, en HLS, del número de fragmentos (`Total fragments`). Con videos grandes así se ve si vienen como un solo archivo o en cientos de partes.
- Como con este modo cualquier página copiada se revisa, **si no tiene video no avisa**: queda en el historial como "No se encontró ningún video en la página".
- Máximo **10** videos por página. El archivo se llama `dominio_título_[id].mp4`; con subcarpetas va a `Video embebido/`.
- No hay ajustes especiales para ningún sitio: si el extractor genérico no encuentra el video (reproductores ofuscados, sitios que re-suben obras ajenas), no se baja.

**Código de una página copiado (HTML):**
- Si copias el **código fuente** de una página (Ver código fuente → Cmd+A → Cmd+C), o una parte de la página con el video dentro, InstaTray lee el HTML y baja el video. Funciona igual al copiar, con *Descargar* en la ventana o con *Descargar enlace copiado ahora*.
- Busca, en este orden: lo que la página reproduce (`<video>`/`<source>`, `og:video`, `contentUrl` de JSON-LD, enlaces `.mp4`/`.m3u8`/`.mpd` aunque estén dentro de scripts o sean rutas relativas, atributos como `data-video`/`data-hls-src`, configuraciones de reproductores como JW Player, Video.js o Clappr: `file:`, `hls:`, `videoUrl:`, `sources: […]`) y después los reproductores embebidos (`<iframe>`, también `data-src`). Los reproductores Plyr que envuelven YouTube o Vimeo (`data-plyr-provider` + `data-plyr-embed-id`) se bajan del sitio original. Las rutas relativas se completan con `<base>` o la URL canónica de la página.
- **Varias calidades del mismo video** (lista `sources` de un reproductor, varios `<source size="720">` dentro de un `<video>`, o archivos como `clip_720p.mp4` y `clip_1080p.mp4`): se baja solo la mejor, y un manifiesto `.m3u8`/`.mpd` es preferido porque trae todas las calidades.
- Lo que la página reproduce se baja aunque *Buscar video embebido* esté apagado (copiar una página con video ya es pedirlo). Los `<iframe>` solo si los reconoce un extractor real (YouTube, Vimeo…), para no bajar anuncios. Si no encuentra nada, prueba la URL canónica de la página.
- Se ignoran `blob:` (reproductores que arman el video en el navegador: copia la página de origen o el `.m3u8`), audio e imágenes. Máximo 5 enlaces por copia. No se usan trucos anti-bot ni un navegador automático: si el servidor del video exige sesión o bloquea, no se baja. Cuando responde **403**, la fila dice «No deja bajar este video fuera de su página» y *Abrir página* abre la página donde estaba el video, para verlo o guardarlo tú a mano.

**Pixiv:**
- Pixiv no aloja videos normales. Lo animado son *ugoira* (cuadros sin sonido), que se convierten a mp4.
- Necesita una conexión **única**: la primera descarga de Pixiv que falle por eso abre la Terminal con `gallery-dl oauth:pixiv`; inicias sesión en el navegador, pegas el código y reintentas la descarga desde el historial.
- Las obras R-18 requieren tener esa opción activada en tu cuenta de Pixiv.

**No soportados:**
- **Threads:** yt-dlp no tiene extractor.
- **Netflix, Crunchyroll, Disney+, Spotify y similares:** tienen protección anticopia (DRM).
- **Sitios que re-suben obras ajenas sin permiso**, aunque gallery-dl los soporte: Kemono, Coomer, nhentai, ExHentai, Hitomi, agregadores de manga, "boorus" y hosts de archivos. Es una decisión a propósito; por eso gallery-dl solo se usa con la lista de plataformas de creadores de arriba.

**Formato:**
- Siempre **mp4 H.264 + AAC**, que se reproduce en QuickTime. Lo de gallery-dl que no venga en mp4 (webm, gif) lo convierte InstaTray con ffmpeg.
- Se prefiere H.264. Si un sitio solo ofrece webm (VP8/VP9, como 9GAG), se convierte a mp4 solo.
- Los parámetros de compartir (`?igsh=`, `?si=`, `?s=46`, `&t=…`) se quitan, y cada enlace pasa a su forma original.

## Ícono

Sin descargas, en la barra de menús se ve solo una **flecha de descarga**, como en las demás apps: macOS la pinta blanca sobre una barra oscura y negra sobre una clara. Los demás íconos son baldosas de vidrio estilo **Liquid Glass** (macOS 26): esquinas continuas, luz suave y un
borde brillante, dibujadas por código en
`back/icon` (en Rust), sin imágenes externas. Vista previa de los estados:

![Los estados del ícono](icon-states.png)

En la barra de menús el ícono lo dibuja un ayudante nativo pequeño (`InstaTrayBar`, en Swift), que ocupa solo lo
que mide el ícono (22 pt + el espacio que macOS deja entre íconos = 38 pt). El fondo lo maneja y, si se cierra, lo
vuelve a abrir. En Windows el fondo pone el ícono directamente en el área de notificación. Los mismos dibujos
(`back/icon`) dan el ícono de la app, el `.ico` de Windows y las baldosas de cada red en la ventana.

| Estado | Ícono |
|---|---|
| Sin descargas (barra de menús) | Solo la flecha de descarga, sin baldosa. En Windows se ve la baldosa aqua: ahí el sistema no adapta el color de la flecha. En macOS, sin el ayudante nativo (`InstaTrayBar`) no hay ícono en la barra |
| Proyecto, `.app` y ventanas | **Aqua** con flecha de descarga blanca |
| Bajando de Instagram | **Multicolor**: amarillo-naranja abajo, morado-azul arriba |
| Bajando de YouTube | **Roja** pareja, de un solo tono, para no confundirla con Instagram |
| Bajando de X | **Grafito** |
| Bajando de Twitch | **Morada** |
| Cualquier otro sitio | **Bronce** |
| Los otros 26 sitios | Un color propio cada uno. Todos están en `icon-palettes.png`. Algunos se parecen (Facebook, Streamable y LinkedIn son azules); al pasar el mouse se ve el sitio |

- **Relleno:** mientras baja, el ícono está deslavado y se va **llenando de color saturado de abajo hacia arriba** según el porcentaje, con una línea brillante en el nivel.
- **Número del centro:**
  - con **una** descarga, es su **porcentaje**, con un `%` pequeño arriba a la derecha (`45%`);
  - con **varias**, es **cuántas hay pendientes**, sin `%` (`3`, o `9+` si son más de 9).
- **Al pasar el mouse** se ve qué se está bajando, de dónde y el progreso en vivo, actualizado cada segundo:
  `YouTube · Big Buck Bunny 60fps 4K… — 17% · 27.9 MB/s · quedan 0:07 · +2 en cola`
  - Con yt-dlp muestra el título del video. Con gallery-dl muestra el nombre del archivo, porque esos sitios no siempre tienen título.
  - Mientras lee el post todavía no hay porcentaje: muestra "preparando…" y la esfera del sitio con la flecha.
  - Sin descargas: "InstaTray — sin descargas"; en pausa: "cola en pausa, N pendientes".

## Windows

La misma app funciona en Windows 10 y 11, en el **área de notificación** (junto al reloj; si no se ve, está bajo la
flecha ^). Todo es igual: ventana, Ajustes, filtros, cookies de Descargas, reintentos y avisos.

**El instalador** (`Install InstaTray.cmd`; ver [Instalar](#instalar)), junto a la carpeta `files` del zip
(ahí van `InstaTray.exe` = el fondo, `InstaTrayWindow.exe` = la ventana, el ícono y el desinstalador):
- instala con **winget** lo que falte: Python 3, ffmpeg y deno (Java ya no hace falta; winget viene con Windows 10/11;
  si no está, abre la Microsoft Store en "Instalador de aplicación");
- pone **yt-dlp y gallery-dl** en un entorno de Python propio (`%LOCALAPPDATA%\InstaTray\tools`), que es lo que
  permite reconocer "cualquier otro sitio" y el video embebido;
- copia la app a `%LOCALAPPDATA%\InstaTray`, crea el acceso directo del **menú Inicio** y pregunta si quieres que
  se abra **al iniciar Windows**; al final la abre. Si había una versión anterior, borra lo que esta ya no usa
  (`InstaTray.jar`, `java.txt`).

Volver a abrir el instalador actualiza todo. **`Uninstall InstaTray.cmd`** quita la app, sus herramientas y los
accesos directos; no toca tus videos. Está en la carpeta `files` del zip y el instalador deja otra copia junto a la
app, en `%LOCALAPPDATA%\InstaTray`, por si ya borraste el zip.

**Diferencias con macOS:**
| | macOS | Windows |
|---|---|---|
| Ícono | barra de menús | área de notificación; **doble clic** abre la ventana, **clic derecho** el menú |
| Videos | `Documentos/Videos` | `Videos\InstaTray` (tu carpeta Videos) |
| Configuración e historial | `~/Library/Application Support/InstaTray` | `%APPDATA%\InstaTray` |
| Requisitos | Homebrew | winget + entorno de Python propio |
| Mostrar el archivo | *Mostrar en Finder* | *Mostrar en carpeta* (Explorador) |
| Avisos | Centro de notificaciones | notificaciones de Windows |
| Conectar Pixiv | Terminal | una ventana de consola |
| Modo oscuro | el de macOS | el de Windows (*Modo de aplicación*) |

La versión de Windows **se probó en un Windows 11 real** (28/12/2026): instalar sobre una versión anterior y desde
cero, desinstalar, el ícono y su menú, la ventana con Ajustes y Acciones, descargas reales de YouTube (bajar,
cancelar, reintentar, extraer el sonido, borrar), el portapapeles y abrir al iniciar sesión. Esa prueba encontró y
corrigió cuatro fallos: la interfaz se cerraba sola a los 2 s de abrir el selector de carpeta, *Mostrar en carpeta*
abría Documentos en vez de la carpeta del video, Ajustes quedaba por debajo de la barra de tareas y, al actualizar
desde una versión con Java, Ajustes decía que el inicio automático abría "otra copia". Quedan sin probar en Windows:
los sitios de gallery-dl, *cualquier sitio*, Pixiv y el uso con varias pantallas. El aviso «Descarga lista» y su clic, que abre el video, se probaron en otro PC con Windows (30/12/2026). Si algo falla, mira
`%APPDATA%\InstaTray\instatray.log`.

## Fondo e interfaz

InstaTray son dos programas que se hablan por un canal local:
- **El fondo** es la app: el ícono y su menú, el portapapeles, la cola, las descargas, los ajustes, el historial y los
  avisos. Funciona solo. Está escrito en **Rust** (carpeta `back/`), para que lo que siempre está abierto gaste lo
  mínimo.
- **La interfaz** (`instatray-window`) es la ventana, Ajustes y Acciones, también en **Rust**, con la biblioteca de
  interfaces [Slint](https://slint.dev) (carpeta `back/window`). Es nativa: no necesita Java ni nada instalado. No
  guarda nada: todo lo pide al fondo. Se puede cerrar (*Cerrar interfaz*) sin que nada se detenga, y *Mostrar
  ventana* la vuelve a abrir.

Al arrancar solo se abre el fondo (lo que menos memoria gasta), y la interfaz se carga la primera vez que pides la
ventana. Si enciendes Ajustes → Inicio → *Cargar también la ventana*, el fondo abre además la interfaz escondida para
que la ventana aparezca al instante, a cambio de unos 10 MB más (y unos 40 MB una vez abierta, porque al cerrarla
queda cargada).
Funciona igual en Windows y en Mac. El canal está descrito en `PROTOCOL.md`, para que cualquiera de las dos partes se
pueda reescribir en otro lenguaje sin tocar la otra.

## Consumo

Está hecha para casi no notarse mientras espera. Medido en reposo, en macOS, con la ventana cerrada: el fondo usa
unos **5,5 MB** de memoria (el fondo anterior, en Java, usaba 64 MB), más ~10 MB del pequeño ayudante nativo de la
barra de menú, y **0 % de CPU**. Para eso:
- La ventana y Ajustes viven en otro proceso, la interfaz (ver "Fondo e interfaz"): con la ventana abierta usa más
  memoria, y *Cerrar interfaz* (o cerrar la ventana) se la devuelve toda al sistema. El fondo nunca carga ventanas.
  Con la ventana abierta la interfaz usa unos **48 MB** y ~0 % de CPU en reposo (la de Java usaba 126–177 MB);
  escondida, unos 10 MB.
- El portapapeles lo vigila el ayudante nativo mirando solo el contador de cambios de macOS; el contenido se lee
  únicamente cuando cambió.
- Nada se repite en reposo: la ventana deja de actualizarse cuando está cerrada y la cola duerme hasta que llega algo.
- La interfaz dibuja con el renderizador por software de Slint (el de OpenGL, femtovg, gastaba más: 61 MB contra
  43) y usa la fuente del sistema, sin fuentes incluidas.

## Archivos del programa

En `~/Library/Application Support/InstaTray/`:

| Archivo | Qué guarda |
|---|---|
| `settings.properties` | Opciones |
| `jobs.tsv` | Descargas de la ventana (últimas 200, con título) |
| `downloaded.txt` | Claves ya descargadas: un enlace repetido no se vuelve a bajar solo |
| `instatray.log` | Registro detallado (menú de la esfera → *Ver registro*) |
| `front.log` | Errores de la interfaz (la ventana), si los hay |

**Cookies:**
- Por cada sitio se usa el `*cookie*.txt` más reciente de Descargas cuyo nombre menciona el sitio. Si no hay, se usa un export general que tenga cookies de ese sitio.
- yt-dlp siempre recibe una **copia filtrada** con solo las cookies de ese sitio (un archivo temporal que se borra al terminar la descarga), y el original no se modifica.
- *Ajustes → Cookies* explica cómo conseguirlas: con tu sesión iniciada en el navegador, exportar las cookies de
  la red a un `.txt` (por ejemplo con la extensión «Get cookies.txt LOCALLY») y guardarlo en Descargas con el nombre
  de la red en el nombre del archivo. Tiene una fila por red social: muestra qué archivo se usa y, con **Elegir…**, deja indicar otro que esté en cualquier carpeta (**Quitar** vuelve al de Descargas). El archivo elegido gana sobre el de Descargas.
- Cada fila tiene además un interruptor para **apagar esa red social**, tenga o no cookies: sus enlaces copiados se
  ignoran (en silencio, solo queda en el registro). Copiarlo y pulsar *Descargar* en la ventana lo baja igual, porque
  ahí lo pides explícitamente. Encendidas por defecto; se guarda como `site.<RED>=off` en `settings.properties`.
- En Windows, Descargas es la carpeta que Windows tenga configurada (aunque se haya movido a otra unidad), no siempre `C:\Users\<tú>\Downloads`.
- Cuando un sitio pida sesión, exporta de nuevo **solo las cookies de ese sitio**. No conviene dejar en Descargas un export de todo el navegador.

## Requisitos (se instalan solos)

InstaTray necesita **Homebrew**, **yt-dlp**, **gallery-dl**, **ffmpeg** y **deno** (Java ya no: la ventana es nativa). No hace falta instalarlos a mano:

- **Al abrir la app**, el lanzador (`Contents/MacOS/InstaTray`) solo revisa que haya Homebrew y arranca el fondo.
- **Si falta Homebrew**, pregunta antes de instalar y abre la **Terminal** con el instalador oficial de Homebrew (`setup.command`), porque Homebrew pide tu contraseña de administrador. Al terminar vuelve a abrir InstaTray.
- **El fondo instala lo que falte** al arrancar (`brew install`; la línea de estado del menú dice "Instalando…"), y también si yt-dlp, gallery-dl, ffmpeg o deno desaparecen con la app abierta. Mientras tanto la cola espera. Si falla, avisa con una notificación.
- **Una vez por semana** actualiza yt-dlp y gallery-dl en silencio, porque los sitios cambian y las versiones viejas dejan de funcionar. Busca y baja la actualización con la cola en marcha; las descargas solo esperan el momento de reemplazar los archivos (la fila dice "actualizando herramientas…"). Si ya están al día, nunca esperan.
- Las instalaciones y actualizaciones quedan en `~/Library/Application Support/InstaTray/instatray.log`.

Para qué sirve cada uno:
- **`yt-dlp`:** descarga los sitios de video.
- **`gallery-dl`:** descarga los sitios de artistas (Pixiv, FANBOX, Fantia, DeviantArt, Misskey, Mastodon).
- **`ffmpeg`:** une el video y el audio, y convierte webm a mp4.
- **`deno`:** yt-dlp lo necesita para YouTube.

## Arrancar al iniciar sesión

*Ajustes → Inicio → Abrir al iniciar sesión.* El interruptor muestra lo que el sistema tiene configurado de verdad:

- **Windows:** crea o borra el acceso directo `InstaTray.lnk` de la carpeta *Inicio* (`shell:startup`), el mismo que
  ofrece el instalador. También revisa los demás accesos de esa carpeta y la clave `Run` del registro del usuario.
- **macOS:** crea o borra `~/Library/LaunchAgents/local.instatray.plist`, que abre `InstaTray.app` al iniciar sesión.
  Un ítem añadido a mano en *Ajustes del Sistema → General → Ítems de inicio* no se ve desde la app: quítalo ahí.

Si el inicio automático abre **otra copia** (por ejemplo, moviste la app o instalaste una versión en otra carpeta), la
fila dice cuál y un clic la cambia: se borran las entradas viejas y queda una sola, la de la copia que está abierta.
Apagarlo borra todas. Solo funciona con la app instalada (`InstaTray.exe` en Windows, `InstaTray.app` en macOS).

## Problemas conocidos y soluciones

| Síntoma | Causa | Solución aplicada |
|---|---|---|
| Doble clic y no pasa nada | La app ya estaba abierta | Instancia única (puerto local `48623`): un segundo doble clic muestra la ventana |
| La ventana abre pero la esfera no sale en la barra | En macOS 26, si el programa corre como proceso del `.app` (`exec`), el sistema no crea su ícono de barra (pasaba con la versión en Java) | El lanzador arranca el fondo **desacoplado** (`nohup … &`) y termina |
| El ícono no aparece al primer arranque | macOS pregunta si InstaTray puede leer **Descargas**, y el programa esperaba esa respuesta en el hilo de la interfaz | Las cookies se buscan fuera del hilo de la interfaz. Si aparece el aviso, pulsa **Permitir** |
| El ícono no avanzaba del 0 % | `--print` pone a yt-dlp en modo silencioso y oculta el progreso | Se pasa `--no-quiet --progress` con una plantilla de progreso propia |
| gallery-dl no mostraba porcentaje | Cuando su salida va a otro programa usa el modo "pipe", que no imprime progreso | Se fuerza `output.mode=terminal`, `output.shorten=false` y `downloader.progress=0`, y la salida se lee partiendo también en `\r` |
| Quedaba un `.part` al cancelar | macOS no deja que el programa **liste** `Documentos`, y además yt-dlp recreaba el archivo si se borraba antes de que muriera | Se espera a que yt-dlp termine del todo y se borran por **ruta exacta** los archivos que anunció |
| "<Sitio> pide sesión" | Cookies vencidas o sin sesión iniciada en ese sitio | Exportar de nuevo las cookies de ese sitio a Descargas |
| "El disco está lleno: libera espacio y reintenta" | Se acabó el espacio; ojo: al llegar al 99 % yt-dlp arregla el formato del archivo y por unos minutos ocupa **el doble** del tamaño del video | Liberar espacio (borrar el `.temp.mp4` que quede) y reintentar: si el video ya se había bajado, no se baja de nuevo, solo se termina de arreglar |
| "Ese post no tiene video" | El post solo tiene fotos | Nada que hacer: solo se descargan videos |
| "Es una transmisión en vivo: no se graba" | El enlace es un directo en curso | Esperar a que termine y copiar el enlace del video guardado |

**¿Qué es un `.part`?** Es un archivo a medio bajar. yt-dlp escribe ahí mientras descarga y, al terminar,
lo renombra o lo une en el `.mp4` final. Si la descarga se corta, queda ese pedazo incompleto, que no se
puede ver. Al cancelar desde la cola, InstaTray lo borra.

## Compilar

```
cd ~/Documents/GitHub/InstaTray
./build.sh
```

`build.sh` hace todo (no necesita Java):

1. Compila en Rust (`back/`, con `cargo build --release`; hace falta [rustup](https://rustup.rs)) el fondo
   (`instatray-back`), la ventana (`instatray-window`) y el dibujante de íconos (`instatray-icon`) para macOS.
2. Dibuja el ícono con `instatray-icon iconset` y lo empaqueta con `iconutil` en `.icns`.
3. Arma `InstaTray.app`: en `Contents/MacOS` el lanzador `src/launcher.sh` (revisa que haya Homebrew y arranca el
   fondo), `instatray-back` e `instatray-window`; en `Helpers` el ayudante `InstaTrayBar.app` (compilado con `swiftc`, una app
   propia para que macOS le deje mandar notificaciones); en `Resources` `setup.command` (instalador de Homebrew), `common.sh` (lo que comparten el lanzador y `setup.command`) y el ícono; `Info.plist` con `LSUIElement` (sin ícono en el Dock) e id
   `local.instatray`.
4. Firma la app con el certificado local «InstaTray Local Signing» si está en el llavero (así macOS recuerda los
   permisos de Descargas y Documentos entre compilaciones); si no, ad-hoc (`codesign -s -`).
5. Copia la app a `~/Applications/InstaTray.app` y crea o actualiza el enlace `~/Documents/InstaTray.app` hacia esa
   copia. No se ejecuta desde el repositorio: macOS no deja que una app guardada dentro de Documentos cree enlaces a
   archivos de Documentos, y sin eso *Ver* no abre en QuickTime.
6. Al final, el zip de Windows (`dist/InstaTray-Windows.zip`): `InstaTray.exe` e `InstaTrayWindow.exe` compilados
   para `x86_64-pc-windows-gnu` (`rustup target add x86_64-pc-windows-gnu` y `brew install mingw-w64`), el `.ico`
   de `instatray-icon ico` y los dos `.cmd`. Sin esas dos herramientas lo salta (`SKIP`) y la app de macOS queda
   igual de lista.

**Pruebas:** `./test.sh` revisa todo de una vez y termina con «ALL OK» o dice qué falló (`FAIL …`):
- Rust: el formato (`cargo fmt`, y `slint-lsp format` para los `.slint`), clippy estricto (modo *pedantic*, los avisos
  cuentan como error) para macOS y Windows, y las pruebas (`cargo test --workspace`: motor, parte compartida, fondo,
  íconos y ventana; entre ellas, que cada texto en español tenga su línea en inglés, una sola vez, y que no sobre
  ninguna: `back/shared/src/lang_check.rs`) medidas con `cargo llvm-cov`, que exige un mínimo de líneas cubiertas;
- compila el fondo falso del canal (`fake_back`);
- dependencias: ninguna declarada sin usar (`cargo machete`) y licencias, avisos de seguridad y orígenes
  (`cargo deny`, `back/deny.toml`);
- con Java 21 (solo para desarrollar): las pruebas del motor en Java (`core/test/`), que la tabla de paridad del motor
  en Rust coincida con lo que responde el de Java.

Lo que falte (una herramienta, el JDK, el destino de Windows) se salta con `SKIP` y el resto corre igual. Imágenes de la ventana sin abrirla:
`back/target/debug/instatray-window --preview <carpeta>`. Para probar la ventana sin el fondo real:
`back/target/debug/examples/fake_back 0` dice su puerto, y luego `instatray-window --port <puerto> --show`.

Si el programa está abierto, ciérralo antes de recompilar (*Salir del todo*, o `pkill -f instatray-back`).

## Estructura

```
InstaTray/
├── build.sh               # compila y arma la .app + acceso directo, y dist/InstaTray-Windows.zip
├── test.sh                # formato, clippy, pruebas y cobertura de back/, dependencias y core/test/
├── PROTOCOL.md            # el canal entre el fondo y la interfaz
├── back/                  # todo el programa, en Rust (cargo workspace)
│   ├── cargo-env.sh       # encuentra cargo (lo usan build.sh y test.sh)
│   ├── engine/            # el motor, igual al de core/ (pruebas de paridad contra Java en tests/)
│   ├── shared/            # lo que leen el fondo y la interfaz: el canal, las filas, la búsqueda, los ajustes, los textos
│   ├── app/               # el fondo: cola, portapapeles, ícono, canal, herramientas (src/main.rs arma las piezas)
│   │   └── examples/fake_back.rs # fondo falso para probar la ventana a mano
│   ├── window/            # la interfaz (instatray-window): la ventana, Ajustes y Acciones, con Slint
│   │   ├── src/           # comportamiento: front.rs (proceso), remote.rs + mirror.rs (canal), view.rs (qué dice
│   │   │                  #   cada fila, con pruebas), downloads.rs, settings.rs, actions.rs, preview.rs (--preview)
│   │   └── ui/            # el dibujo (.slint): theme (Liquid Glass), widgets, rows, downloads, settings, actions…
│   └── icon/              # los íconos (barra, app, .ico, baldosas de la ventana); bin instatray-icon
├── core/                  # el motor de descargas como biblioteca (paquete instatray.core, solo el JDK)
│   ├── src/instatray/core/ # Site, Link(s), Cookies, Probe, Fetch, Quality, Progress, Tools (y sus piezas internas)
│   └── test/instatray/core/ # sus pruebas (herramientas falsas en carpetas temporales)
├── pom.xml + jitpack.yml  # publican solo el motor en JitPack
├── src/
│   ├── InstaTrayBar.swift # ayudante nativo: el ícono y su menú en la barra (build.sh lo compila con swiftc)
│   ├── launcher.sh        # lanzador del .app: ofrece instalar Homebrew si falta y arranca el fondo
│   ├── common.sh          # lo que comparten el lanzador y setup.command (idioma, Homebrew)
│   └── setup.command      # instalador de Homebrew (se abre en Terminal)
├── docs/                  # imágenes del README (la ventana sale de `instatray-window --preview`)
├── icon-states.png        # vista previa de estados (generada con `instatray-icon sheet DIR`)
├── icon-palettes.png      # color de cada sitio (ídem)
├── lang/en/               # los textos en inglés (español<TAB>inglés), una tabla por pantalla o parte del fondo
├── windows/               # instalador y desinstalador de Windows: build.sh mete cada .ps1 dentro de un .cmd
├── build/                 # generado
├── dist/                  # generado: InstaTray-Windows.zip
└── InstaTray.app          # generado
```

## El motor como biblioteca

Lo que reconoce enlaces, elige cookies y baja **un** video con yt-dlp o gallery-dl está en `core/` como una biblioteca aparte (paquete `instatray.core`, sin dependencias: solo el JDK, Java 21). InstaTray usa una copia idéntica en Rust (`back/engine`, con pruebas de paridad), y otras apps pueden usar la de Java desde [JitPack](https://jitpack.io/#vaoan/InstaTray):

```xml
<repositories>
  <repository><id>jitpack.io</id><url>https://jitpack.io</url></repository>
</repositories>
<dependency>
  <groupId>com.github.vaoan</groupId>
  <artifactId>InstaTray</artifactId>
  <version>core-1.0.8</version>
</dependency>
```

- `Links.find(texto)`: los enlaces de video de los sitios conocidos.
- `Cookies.find(carpeta, sitio)`: el archivo de cookies del sitio en la carpeta que elijas.
- `Fetch.run(pedido, herramientas, oyente)`: baja el enlace y avisa el progreso. El pedido puede llevar una `Quality` (tope de resolución; sin ella, la máxima) y cuántos pedazos bajar a la vez (`Fetch.FAST_FRAGMENTS` = modo rápido; sin indicarlo, uno). Para cancelar, se interrumpe el hilo que lo llamó.
- La biblioteca **no instala nada**: quien la usa le dice dónde están yt-dlp, gallery-dl y ffmpeg (`Tools`).

Cada versión es una etiqueta `core-X.Y.Z` del repositorio. Licencia: BSD Zero Clause (`LICENSE`).

## Pruebas hechas

Lo que se probó a mano, con descargas reales, en cada tanda de cambios.

<details>
<summary>Ver el registro de pruebas</summary>

### Primera tanda

- **Enlaces:** 39 formas de enlace de los 20 sitios se reconocen con su URL limpia. 12 perfiles, canales y páginas del sitio se ignoran (perfil de TikTok, subreddit, página de Facebook, canal de Kick/Twitch, `streamable.com/login`, `imgur.com/upload`, canal de Vimeo, perfil de Bluesky y de Pinterest, etc.).
- **Sitios nuevos con yt-dlp** (consulta sin descargar):
  - Funcionan: Dailymotion, Streamable, Bilibili, TikTok, 9GAG y Bluesky.
  - Reddit pidió sesión (hacen falta sus cookies).
  - El video de prueba de Vimeo ya no existe.
- **Descargas reales de punta a punta** (copiando el enlace al portapapeles), todas en mp4 H.264:
  - TikTok, 9GAG (convertido desde webm), Facebook, Pinterest, Kick, Imgur (`.gifv`, sin audio por ser un GIF), LinkedIn, Snapchat Spotlight y Rumble.
  - Los enlaces vivos se sacaron de los casos de prueba del propio yt-dlp. Los archivos de prueba se borraron después.
- **Directo de Rumble rechazado bien:** un canal 24/7 (`is_live: True`) falló con "Es una transmisión en vivo: no se graba", como se esperaba.
- **No funcionan hoy sin más:**
  - **Vimeo y Reddit** exigen sesión incluso para videos públicos: hay que exportar sus cookies (`vimeo.com_cookies.txt`, `www.reddit.com_cookies.txt`).
  - **Tumblr** respondió 403 a los 18 enlaces de prueba de yt-dlp: hoy bloquea a yt-dlp.
- **Requisitos:**
  - La actualización semanal de yt-dlp corrió sola al abrir.
  - **Sin probar:** el caso sin Homebrew (mostraría un diálogo y abriría la Terminal).
- **Descargas reales:**
  - YouTube, con las cookies correctas elegidas solas, en H.264 + AAC verificado con `ffprobe`.
  - Instagram, X y Twitch, también con cookies.
- **Cookies:** de un export general solo pasan las de los dominios de cada sitio (`.instagram.com`, `.youtube.com`, `x.com` + `twitter.com`, `.twitch.tv`).
- **Ícono:**
  - Una descarga: el número es el porcentaje con `%` en superíndice (`36% → 37% → 38%`).
  - Dos en cola: muestra `2`, y vuelve al porcentaje al quedar una.
  - El relleno sube `5 → 15 → 35 → 70 → 90 → 95 %`.
- **Cola:**
  - Pausar con 3 en cola: ninguna empieza.
  - *Poner primero* reordena, *Cancelar* quita una en espera.
  - Reanudar baja en el nuevo orden.
  - Cancelar a mitad de la descarga borra el `.part` (verificado: 0 restos).
- **Reintentos:** un enlace falso se reintentó 3 veces en silencio (10 s, 20 s y 30 s) y solo notificó al final.
- **Silencio:** al abrir no aparece ninguna ventana (verificado con la lista de ventanas). Un segundo doble clic sí la muestra.

### Segunda tanda (gallery-dl, sitios nuevos y tooltip)

- **Enlaces:** 17 formas de enlace de los 10 sitios nuevos se reconocen. Se ignoran 13 páginas: perfiles de Pixiv, Fantia, Misskey, Mastodon, Iwara y Patreon, la galería de DeviantArt, la portada de Newgrounds, el perfil de Weibo y el sitio de re-subidas que no se soporta. Los 39 + 12 casos anteriores siguen igual.
- **Descargas reales de punta a punta**, todas en mp4 H.264 + AAC:
  - Mastodon y Misskey (gallery-dl), con posts públicos no marcados como sensibles sacados de sus APIs públicas.
  - Weibo y Patreon (yt-dlp, post público).
- **Porcentaje de gallery-dl:** en Mastodon el ícono pasó de la flecha a `2% → 4% → … → 99%`. En Misskey, con 2 en cola, mostró `2` mientras el relleno subía.
- **Tooltip en vivo:** `YouTube · Big Buck Bunny… — 1% · 14.0 MB/s · quedan 0:17` → `17% · 27.9 MB/s · quedan 0:07` → `35%…`. Al cancelar o terminar vuelve a "sin descargas".
- **No probado de verdad:**
  - **Pixiv**, **FANBOX** y **Fantia**: necesitan tu cuenta.
  - **DeviantArt**: no tenía un enlace público con video.
  - **Iwara**: el extractor responde, pero el video de prueba era para adultos y no se bajó.
  - **Newgrounds**: respondió 403 a los 4 enlaces de prueba; hoy bloquea a yt-dlp.

### Tercera tanda (cualquier sitio)

- **Detección:** de 12 enlaces mezclados, se tomaron Niconico, SoundCloud y TED (yt-dlp) y un artwork de ArtStation (gallery-dl). Se ignoraron un canal de YouTube, un canal de Twitch, un perfil de ArtStation, una búsqueda de Google y portadas sueltas. Consulta: ~1 s la primera vez, instantánea después.
- **Descargas reales:** Niconico `sm9` (mp4 H.264) y una pista de SoundCloud (mp4 de solo audio).
- **ArtStation:** gallery-dl corrió; el post solo tenía imágenes y dijo "Ese post no tiene video ni animación".
- **TED:** el extractor de yt-dlp 2026.08.19 está roto ("the JSON object must be str…"); es un problema de yt-dlp, no de InstaTray.

### Cuarta tanda (video embebido)

- **Consulta:** una página de w3schools con `<video>` y un `.m3u8` público de prueba (test-streams.mux.dev) van al extractor genérico; Vimeo sigue yendo a su extractor y un canal de YouTube sigue ignorado.
- **Descarga real en la app:** la página de w3schools bajó sus 2 videos (`HTML5MediaEmbed`, mp4 directo por HTTP). El HLS de prueba lo reconoce como `m3u8_native` 1080p.
- **Sin video:** un artículo de example.com terminó en "No se encontró ningún video en la página", sin notificación.
- **Modo apagado:** la misma página de w3schools se ignora.

</details>
