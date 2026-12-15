# Krampsta

**Native AI Coding Agent** — una aplicación de escritorio nativa, escrita en Rust y dibujada con
[Rune](https://github.com/anomalyco/rune), para trabajar con agentes de IA que exploran
repositorios, editan código y ejecutan herramientas.

Krampsta = **K**ristian + **Rune**. Sin Electron, sin Tauri, sin WebView, sin HTML/CSS: la interfaz
la renderiza Rune en la GPU (wgpu) en macOS, Windows y Linux.

![Krampsta](assets/screenshots/krampsta.png)

> Estado: **bootstrap funcional (v0.1)** y primer proveedor real: OpenAI y servidores compatibles
> (llama.cpp, vLLM, Ollama…). Sin proveedor configurado, el agente es un `MockAgent` simulado (sin red).

## Qué hace hoy

- Ventana nativa de 1200×800, redimensionable (mínimo 760×520), tema oscuro por defecto: el
  tema **OpenCode** de Rune (`rune-theme-opencode`, el mismo de Rugents), con Inter e IBM Plex Mono.
- **Sidebar**: identidad de Krampsta, *New session* (`Ctrl+N`: una sesión sin carpeta, listada suelta
  encima de «Workspaces», que habla con el modelo sin herramientas de archivos), búsqueda y la sección **Workspaces**: cada
  proyecto es una fila (chevron para plegar, insignia con sus iniciales, nombre, cuántas sesiones
  tiene y un spinner o punto si un agente suyo trabaja o espera permiso) con sus sesiones debajo
  sobre una guía, la activa marcada. Un workspace abierto lleva «+» para una sesión nueva en él y
  un menú (clic derecho) para renombrarlo, cambiar el color de su insignia o cerrarlo: las
  sesiones que se crean ahí sí trabajan en ese repo. El nombre y el color elegidos (doble clic en
  la fila también lo renombra) se guardan en los ajustes por carpeta; sin elegir, el nombre es el
  de la carpeta y el color sale de él. Sirve para distinguir worktrees que se llaman igual.
  Pulsar un proyecto no abierto abre su carpeta. Abajo,
  *Settings*. Doble clic en una sesión
  (o «Rename» en su menú) la renombra en el sitio: Enter guarda, Escape cancela. El campo de
  búsqueda (`Ctrl+Shift+F`) filtra la lista por título y por el texto de los mensajes. Su ancho se
  cambia arrastrando el borde (doble clic: el de serie) y se guarda; plegada (`Ctrl+Shift+B`, el
  botón de la barra o arrastrando el borde casi a cero) deja una barra de iconos: nueva sesión,
  agentes (con un punto si uno trabaja o espera), buscar (abre la barra en el campo), una
  insignia por workspace abierto y ajustes.
- **Vista «Agents»** (`Ctrl+Shift+A`/`⇧⌘A`, líder y `a`, la fila «Agents» de la barra lateral o el
  botón de la barra superior; elegir una sesión vuelve a su conversación): una tarjeta en vivo por cada sesión que ha
  trabajado desde que abriste Krampsta, con lo que hace ahora, lo que espera de ti (permitir o
  denegar ahí mismo), los archivos que ha tocado (con un punto los que esperan revisión) y su último
  cambio como diff, que se sustituye con cada edición, y su contexto; debajo del workspace dice la
  **rama** en la que trabaja (o **worktree**, con su icono, si la carpeta es un worktree de
  Krampsta). «Open» lleva a su conversación y «Stop» la para. Las que piden permiso salen primero;
  las que han terminado y aún no has abierto muestran **Your turn**. **`Ctrl+Shift+J`**/`⇧⌘J` o líder
  y `y` va al **siguiente agente que espera** (permiso o tu respuesta): en la vista baja a su tarjeta
  y le pone el foco; desde una conversación abre la sesión siguiente en la lista. En el campo de
  cada tarjeta le escribes sin salir de la vista: si trabaja, le llega al momento y lo lee antes de
  su siguiente paso (como `Ctrl+Enter` en el composer); si ha terminado, es su siguiente mensaje.
- **Mapa del repositorio** (`Ctrl+Shift+M`/`⇧⌘M`, líder y `m`, o su botón de la barra superior):
  en lugar de la conversación, todos los archivos del proyecto (los que lista «Files») como
  rectángulos cuya área es su tamaño, dentro del de su carpeta. «Activity» (por defecto) los colorea
  por lo que les pasó, de lo más urgente a lo menos: espera revisión, lo cambió un agente, cambió
  en Git o lo leyó un agente; con borde el que un agente lee ahora, y el resto apagado. «Kind» los
  colorea por tipo (código, tests, documentación, configuración, multimedia). Al pasar el ratón
  dice su ruta, su tamaño y qué le pasó; las carpetas demasiado pequeñas para abrirse salen como
  un bloque, del color de lo más urgente que tienen dentro.
  El mapa se acerca y se desplaza: arrastrar lo mueve, `Ctrl`+rueda o pellizcar acerca, pulsar
  una carpeta la encuadra y doble clic (o `0`) lo encaja entero; al acercar se abren carpetas y
  salen nombres que no cabían, con el texto siempre del mismo tamaño. Pulsar un archivo lo elige,
  y debajo del mapa salen su ruta y tamaño, «Mention in the message», «Show in Files» y un botón
  para ir a cada sesión que lo leyó o lo cambió.
  **Repetir una sesión** en el mapa («Replay» en su cabecera, para la sesión elegida, o «Replay on
  the map» en la línea de tiempo de una sesión): sus pasos uno tras otro, acelerados (1×, 2× o
  4×), con los archivos encendiéndose según los leyó y cambió, el del paso con borde, el contexto
  llenándose y el diff de cada cambio. Se pausa, se reanuda y se recorre con el deslizador.
  Desde el paso que muestra, igual que desde cada paso de la línea de tiempo (sus botones salen
  al pasar el ratón), la sesión se **bifurca** o **vuelve atrás**: desde un mensaje tuyo, antes de
  él; desde cualquier otro paso, tras el turno en que pasó, porque los archivos se guardan por
  turno.
  **Modules**, en su cabecera, dibuja en su lugar el grafo de dependencias: una flecha de cada
  archivo de código a los que usa (Rust: `mod`, `crate::`, `super::` y los demás crates del
  workspace; JavaScript y TypeScript: `import` y `require` relativos; Python: `import`), con los
  colores de actividad del mapa y el recorrido de la sesión numerado y con sus enlaces en violeta;
  también durante una repetición. Un grafo grande muestra lo que tocaron los agentes y sus vecinos.
  El recorrido sale de las llamadas que nombran un archivo (`read_file`, `edit_file`…) y de los
  archivos que encontró una búsqueda, si fueron cinco o menos (una más amplia no se pinta, y la línea
  lo cuenta); si la sesión sólo ejecutó comandos, la línea bajo el título lo dice en vez de dejar el
  grafo gris sin más.
- **Varios proyectos a la vez**: abrir otra carpeta la añade como workspace sin cerrar las
  demás, y sus agentes siguen trabajando. Cada sesión usa las herramientas de su carpeta, y lo
  que propone espera en el panel de cambios de su workspace. Elegir una sesión pone su workspace
  en pantalla (panel de cambios, Files y Git). Las carpetas abiertas vuelven a abrirse al arrancar,
  y la sesión que tenías en pantalla también (si no hay ninguna, la más reciente del workspace).
- **Panel principal**: título de la sesión, historial (usuario a la derecha, Krampsta a la
  izquierda con Markdown y bloques de código coloreados, cada uno con su botón **Copy**), indicador
  de estado del agente
  (`Idle`, `Running`, `Completed`, `Failed`, `Cancelled`) y *composer* que crece con el texto.
  Una imagen pegada (`Ctrl+V`, PNG de hasta 5 MiB y 24 megapíxeles) se adjunta al mensaje, hasta
  8 por mensaje: con varias, cada una lleva su número (#1, #2…) en el composer y en la
  conversación, y el modelo las recibe con ese número delante, así que el texto puede nombrarlas
  («¿qué cambia de #1 a #2?»); la × de una la quita y las siguientes suben un número. Sólo las envían los proveedores que leen imágenes (hoy, ChatGPT) y se guarda con el historial,
  como archivo aparte (`images/` junto a las sesiones).
- **Panel derecho**: los cambios que propone el agente, como diff (`rune-kit` `DiffView`): cada
  archivo se acepta o rechaza entero desde su cabecera, y cada bloque desde debajo;
  se oculta/muestra desde la barra (`Ctrl+J` / `⌘J`). Su cabecera elige la vista con seis iconos
  (± **Changes**, la rama **Git**, la carpeta **Files**, la consola **Terminal**, el globo **Browser** y
  el de las **Skills**;
  el nombre sale al pasar el ratón y lo leen los lectores de pantalla). **Git** muestra lo que difiere
  del último commit (preparado o no, y los archivos sin seguimiento), en un diff de sólo lectura
  que lee `git`; los binarios o los muy grandes sólo se nombran. Una imagen cambiada (PNG o JPEG) lleva
  **«Compare …»**: abre la versión del último commit y la de la carpeta, una sobre otra con un
  deslizador que mueve dónde se juntan, o lado a lado con lo que difiere iluminado (rojo en la vieja,
  verde en la nueva) por un sombreador en la GPU, y dice qué parte de los píxeles cambió. Su pestaña **History** muestra los
  commits de todas las ramas, los más nuevos arriba, como un grafo, con las ramas, las remotas y las
  etiquetas que los señalan, el autor y cuándo; al pulsar uno se ve lo que cambió respecto a su primer
  padre (hasta 400 commits). Encima, **Fetch** trae lo nuevo de los remotos; **Pull** adelanta la
  rama a su upstream sólo si no hace falta un merge; **Push** la sube (y, sin upstream, la crea en
  origin). Un commit abierto ofrece **Check out** (sin rama, *detached*), **Cherry-pick** y
  **Revert** sobre la rama actual; si chocan, se deshacen solos y no cambia nada. Todo salvo Fetch
  pide confirmación, y una línea dice qué pasó. Encima, la rama en que estás: elegir otra la
  cambia (no con un agente trabajando ni con cambios propuestos sin revisar en ese workspace; si
  Git se niega por cambios sin confirmar, lo dice). Si las ramas no se pueden leer, en su lugar se
  ve el motivo y **Retry**; el diff sigue a la vista. **Worktree** pide el nombre de una rama nueva
  y la saca, desde la actual, en una carpeta propia junto al repositorio
  (`<repositorio>.worktrees/<rama>`), que se abre como otro workspace con una sesión nueva: dos
  agentes trabajan a la vez sin pisarse los archivos. Una rama que ya está en otro worktree no
  sale en el selector (Git no deja sacarla dos veces). El menú del workspace de un worktree hecho así ofrece **«Remove
  worktree…»**: tras confirmar, borra su carpeta (Git se niega si tiene cambios sin confirmar, así
  que no se pierde nada) y, si lo dejas marcado, su rama cuando ya está fusionada; si no lo está, la
  rama se queda y lo dice. El workspace se cierra y sus sesiones siguen en la lista. Debajo, mientras hay algo que confirmar, el mensaje del
  **commit**: «Write message» hace que el agente lo escriba a partir del diff (con el modelo elegido
  en el composer y el estilo de los últimos commits; pulsarlo otra vez lo para), y **Commit**
  (`Ctrl+Enter` / `⌘Return` en el campo) confirma todo lo que difiere en la carpeta del proyecto,
  archivos nuevos incluidos, sin tocar el resto del repositorio. No con un agente trabajando en
  ese workspace; si Git se niega (falta tu nombre, un hook falla), lo dice y el mensaje se queda. Y a **Files**: el árbol
  de archivos del proyecto (`Tree` de rune-kit), como lo deja `.gitignore`, con un filtro y una marca
  en los archivos (y carpetas) con cambios propuestos; abrir un archivo (doble clic o Enter) añade
  su ruta al mensaje. Es también el **mapa de los agentes**: lo que leyeron los que trabajaron en
  este arranque lleva un ojo (encendido en el que leen ahora; su ayuda dice quién lo leyó) y lo que
  cambiaron, sus líneas `+/−`; el botón «Files map» de la vista «Agents» lo abre.
  **Skills** lista las skills que leyó el agente de la sesión seleccionada, como el menú junto al
  composer (ver «Skills cargadas»); su **+** añade una skill al proyecto desde GitHub.
  **Browser** (líder + `U`) muestra en directo la página del navegador del agente, encajada en el
  panel, con su título en la cabecera; atrás, adelante, recargar y una barra de dirección para abrir
  tú una página (`localhost:3000` va por `http`, lo demás por `https`). Sólo se retransmite mientras
  la vista está a la vista. La página es tuya también: un clic (y arrastrar, para seleccionar), la
  rueda y, tras pulsar en ella, el teclado le llegan; `Ctrl+V` pega el texto de tu portapapeles. Lo
  que copias dentro de la página se queda en el portapapeles del navegador, no en el del sistema.
- **MockAgent**: al enviar un mensaje publica `Started`, «piensa», llama a una herramienta
  simulada (`list_files`), transmite la respuesta palabra a palabra y termina con `Completed`.
  Un mensaje que empieza por `/fail` simula un fallo; **Stop** cancela la ejecución.
- **Herramientas**: con un proveedor real, el agente lee el proyecto (la carpeta desde la que
  se abre Krampsta) con `list_files`, `search` y `read_file`, y cada llamada aparece como tarjeta
  plegable en el chat. Para cambiar código usa `edit_file`, que sólo **propone**: nada se
  escribe hasta que lo aceptas en el panel de cambios. Con `run_command` ejecuta comandos en esa
  carpeta (PowerShell en Windows, `sh` en el resto): la salida se ve en directo en la tarjeta (la
  de un programa de Windows que escribe en UTF-16, como el `bash` de WSL, también se lee como texto), y
  cada comando pide permiso (una vez, siempre o denegar) salvo que lo cubra una regla de
  `permissions.json`, en la carpeta de configuración (`%APPDATA%\krampsta` en Windows). Lo que se
  ejecuta queda en `commands.log`. El modelo recibe el principio y el final de la salida (8 KB y
  24 KB); si un comando imprime más, la salida entera (hasta 4 MB por comando y 16 MB en total, sólo
  en memoria) se guarda para la sesión que lo lanzó, y el agente lee el tramo omitido por líneas o
  busca en él con `command_output` (por tandas: la respuesta dice cuántas coincidencias quedan y desde
  qué línea seguir), sin
  volver a ejecutarlo. Un proceso largo, como el servidor de desarrollo del proyecto, lo deja
  corriendo en **segundo plano** (`background: true`, con el mismo permiso que cualquier comando):
  responde con lo primero que imprime y un número con el que `command_output` lee lo que lleva
  impreso, por páginas, y `stop_command` lo para con todo lo que arrancó. Como mucho cuatro a la
  vez; se paran solos al cerrar el proyecto o Krampsta. Para saber cómo está el repositorio no necesita un
  comando: `git_status` le da, sin pedir permiso, la rama, cuánto va por delante o por detrás de
  su upstream y los archivos del proyecto preparados, sin preparar, sin seguimiento o en conflicto,
  más los cambios que propuso y aún no están en disco. Sólo lee. Leer un archivo de secretos (`.env`, claves `*.pem`, `id_rsa`,
  `credentials.json`…; no `.env.example`) también pide permiso, porque lo que dice llegaría al
  modelo, y `search` nunca mira dentro de ellos. Una búsqueda con más de 200 coincidencias se lee por
  páginas, ordenadas por ruta: la primera da un cursor, y las demás salen de lo ya encontrado, sin
  recorrer el proyecto otra vez; si un archivo con coincidencias cambió entre medias, la página lo
  dice. Con `pending: true`, el agente puede ejecutar, por ejemplo,
  `cargo check` en una copia temporal con los cambios pendientes, sin aplicarlos. La copia incluye
  los archivos locales no ignorados y excluye `.git` y el `target` de la raíz. La copia se descarta
  al acabar, pero Cargo compila en una carpeta propia de la caché del usuario
  (`krampsta/check-target`), así que la siguiente comprobación no recompila las dependencias.
  Para comprobar un cambio, el agente usa `run_checks`: ejecuta los pasos uno tras otro (por
  defecto, el plan que el proyecto declara en `.krampsta/checks.json`; sin él, los que dicen sus
  archivos: `cargo fmt`, `clippy` y `test`, o los scripts `lint`, `typecheck` y `test` de npm; o
  los que él pase) con un solo permiso para todos, y la
  tarjeta muestra cada paso con su estado, su duración y, si falló, las líneas que dicen por qué.
  La salida entera de cada paso que corrió, haya pasado o no, se guarda en memoria y el agente la
  lee o busca en ella con `command_output` (el informe da su número).
  Un paso que falla salta los siguientes, salvo con `keep_going`; también admite `pending: true`.
  En `.krampsta/checks.json` el proyecto nombra sus planes y cuál va por defecto (Krampsta trae
  `quick` y `full`, el de AGENTS.md); el agente elige otro con `plan`, y el informe y la tarjeta dicen
  de dónde salieron los pasos, así que un «todo pasó» de la detección no se confunde con el plan
  completo. Un paso puede llevar `windows`, el comando que corre allí en lugar de `command` (Krampsta
  ejecuta en PowerShell en Windows, y `bash` sería el de WSL: el paso de capturas usa el de Git). Un
  plan sólo propone comandos: los permisos siguen decidiendo.
  Se aplican los mismos permisos, y el diálogo que pregunta dice que el comando corre en esa copia
  (no en la carpeta) y no ofrece aplicar antes los cambios. La copia temporal cambia la carpeta de
  trabajo del comando, pero no lo aísla del sistema: eso lo hace el sandbox. **Los comandos corren
  en un sandbox** (en Linux, Landlock, kernel 5.13 o posterior; en macOS, `sandbox-exec`; en
  Windows, un token restringido, como el sandbox de Codex): leen y ejecutan lo que quieran, pero
  sólo escriben en el proyecto, su carpeta de compilación, los temporales y las cachés de las
  herramientas (`~/.cargo`, `~/.rustup`, `~/.cache`, `~/.npm`; en Linux y macOS también `/dev`, y
  en macOS `~/Library/Caches`); escribir en otro sitio da «Permission denied» (en macOS,
  «Operation not permitted»; en Windows, acceso denegado, también en el registro), y en Linux
  `sudo` no funciona. Se añaden carpetas o se apaga en `permissions.json`:
  `"sandbox": {"writable": ["~/.gradle"]}` o `"sandbox": {"enabled": false}`. Con un kernel sin
  Landlock, un macOS sin `sandbox-exec` o un Windows donde no se pueda crear el token, el comando
  corre sin sandbox, y `commands.log` lo apunta (`"sandbox"`). La tarjeta de cada comando lo dice
  en su cabecera: un candado y «sandbox» si corrió dentro, «no sandbox» en ámbar si no se pudo
  confinar, y «No output» si terminó sin imprimir nada.
  - **En Windows** los comandos tienen su propia carpeta temporal (`%TEMP%\krampsta-sandbox`, que
    ven como `TEMP`) y la caché de npm es `%LOCALAPPDATA%\npm-cache`. Para dejarles escribir,
    Krampsta añade a cada una de esas carpetas un permiso (un ACE) para un SID suyo, distinto por
    carpeta y guardado en `sandbox-sids.json`, en su carpeta de configuración. Ese permiso se
    queda en el disco (se ve con `icacls`) y no da acceso a nadie más. La primera vez, Windows lo
    copia a todo lo que ya hay en la carpeta: en un proyecto grande, el primer comando tarda (menos
    de un minuto con ~600 000 archivos entre este repositorio, `~/.cargo` y `~/.rustup`); los
    siguientes, nada.

  Los comandos no ven las claves de los proveedores de IA del
  entorno (`OPENAI_API_KEY` y similares), porque lo que escriben llega al modelo.
- **`!comando`**: un mensaje que empieza por `!` (`!cargo test`) ejecuta ese comando en la carpeta del
  proyecto, sin modelo y sin pedir permiso (escribirlo ya es tu decisión; una regla `deny` sigue
  mandando). Su salida sale en una tarjeta como las del agente, se para con Escape dos veces y se
  queda en la conversación: el agente la ve en el turno siguiente, sabiendo que el comando fue tuyo.
- **Pegados largos**: pegar 15 líneas o más (o 1.500 caracteres) en el composer no llena el campo:
  el texto queda en un chip («Pasted text · 240 lines»). Pulsarlo lo despliega en el campo y su ×
  lo quita; al enviar, va tras lo que escribiste, separado por una línea en blanco.
- **Mensajes largos plegados**: en el chat, un mensaje tuyo de más de 12 líneas (o 1.500
  caracteres) muestra sus 8 primeras y un botón «N more lines» que lo despliega entero («Show less»
  lo pliega otra vez). La burbuja se ajusta al ancho de la columna.
- **Escribir mientras el agente trabaja**: Enter con una sesión en marcha deja el mensaje en cola,
  encima del composer (su × lo quita). Cuando la ejecución termina bien, la cola sale sola como el
  mensaje siguiente (varios, separados por una línea en blanco); si falla o la paras, vuelve al
  composer sin enviar, delante de lo que estés escribiendo. Sólo texto: una imagen espera a que
  acabe. Escape dos veces seguidas (en menos de 0,7 s) con el cursor en el composer para el agente;
  la primera sólo avisa debajo.
- **Redirigir al agente sin pararlo**: la flecha de un mensaje en cola, o `Ctrl+Enter` (`⌘Enter`)
  al escribir, se lo manda ya: el agente lo lee antes de su siguiente paso, tras los resultados de
  sus herramientas, y sigue trabajando con él. Mientras espera sale como «Sent» sobre el composer;
  al leerlo entra en la conversación como tuyo, entre los pasos. Si la ejecución acaba antes de otro
  paso, vuelve a la cabeza de la cola y sale (o se devuelve) con ella.
- **Título automático**: tras el primer mensaje de una sesión, el modelo con que trabaja escribe un
  título de 2 a 6 palabras en el idioma del mensaje (una petición corta, sin herramientas, cuyos
  tokens cuentan en Usage). Hasta que llega se ve la primera línea del mensaje; si renombras la
  sesión antes, se queda tu nombre. El agente simulado no lo hace.
- **Recuperar prompts**: ↑ con el composer vacío trae el último mensaje que enviaste en la sesión;
  más ↑, los anteriores, y ↓ vuelve hacia el más nuevo y, pasado éste, al composer vacío. En cuanto
  editas el texto recuperado es un borrador normal y las flechas mueven el cursor.
- **Adjuntar archivos**: arrástralos desde el explorador al composer, o pulsa su **+** para
  elegirlos (varios a la vez). Cada imagen PNG o JPEG se adjunta como al pegarla (un JPEG se envía
  como PNG). Un archivo del proyecto se menciona por su ruta relativa, como al elegirlo en la vista
  «Files», y el agente lo lee con sus herramientas. Cualquier otro archivo de texto, de cualquier
  carpeta, va dentro del mensaje: una pastilla con su nombre («deploy-plan.md · 44 lines») que
  envía su ruta y su contenido (hasta 256 KiB); pulsarla lo muestra en el campo y su × lo quita.
  Un binario o una carpeta no se adjuntan, y el composer dice por qué.
- **Comandos y skills con `/`**: escribe `/` al principio del composer y una lista ofrece los
  comandos de Krampsta (los de la paleta, como `/new-session` o `/show-git`, y `/compact` para
  resumir la conversación ya) y las skills del proyecto (`.agents/skills`, `.claude/skills`), filtrados
  por lo que escribes. ↑/↓ eligen, Enter o Tab lo toma y Escape la cierra. Un comando se ejecuta y
  el `/` desaparece; una skill deja «Use the … skill (ruta): » para que sigas escribiendo. Un texto
  que no coincide con nada (`/fail` al agente simulado) se envía tal cual.
- **Skills del proyecto**: salen en la lista de `/` del composer. El **+** de la vista «Skills»
  del panel derecho añade una desde una carpeta de
  un repositorio (`https://github.com/dueño/repo/tree/main/skills/nombre`, el repositorio si su
  raíz tiene `SKILL.md`, o el enlace a su `SKILL.md`): Krampsta la descarga entera (sólo texto,
  hasta 64 archivos y 1 MB) y te enseña cada archivo tal cual antes de escribir nada; sólo «Add
  skill» la guarda en `.agents/skills/<nombre>` (o en `.claude/skills` si el proyecto ya usa esa
  carpeta), nunca encima de otra. No se ejecuta nada: una skill son instrucciones, y sus comandos
  te siguen pidiendo permiso. Queda en la lista de `/` en el momento.
- **Instrucciones del proyecto**: al abrir una carpeta, el agente recibe su `AGENTS.md` de la raíz
  (hasta 32 KB) y la lista de sus skills. Si alguna subcarpeta tiene su propio `AGENTS.md` (un
  monorepo, con uno por paquete), recibe sólo la lista de esas rutas, y lee el de una carpeta con
  `read_file` antes de trabajar en ella; sus reglas mandan allí. Se salta lo que oculta
  `.gitignore`. Nada de eso concede permisos: los comandos y los cambios siguen pasando por ti.
- **Skills cargadas**: el agente sólo recibe el nombre de cada skill; la carga al leer su `SKILL.md`,
  y esa lectura sale en el chat como «Skill loaded» con su nombre. Junto al anillo de contexto, un
  número dice cuántas cargó la sesión; pulsarlo las lista con lo que el modelo aún recibe de su
  guía: «In context» (entera), «In part» (recortada, o leída a medias) u «Out of context» (ya no
  le llega: no cupo en lo que se reserva a las skills y quedó vieja, o quedó dentro de un resumen). Pulsar una lleva a donde la leyó, con la tarjeta desplegada; sus botones
  abren la guía en la vista «Skills» del panel derecho (su `SKILL.md` dibujado como Markdown, en lugar de la lista; la flecha vuelve a ella) y, si ya no la tiene entera, empiezan el mensaje que le pide releerla.
  Una guía leída con un comando (`cat`) no cuenta. Se lee siempre entera, aunque el modelo pida
  sólo sus primeras líneas, sin cortar sus líneas largas (hasta 256 KB), y lo mismo los `.md` de la carpeta de la skill (`reference.md`, `examples/…`). En los turnos siguientes, la última lectura de cada uno vuelve entera al modelo por vieja que sea, mientras quepan entre todos en 32 KB; lo que no cabe envejece como cualquier resultado. Cada tarjeta de la vista «Agents» tiene el
  mismo menú abajo, con las skills de su agente.
- **Contexto usado**: junto al interruptor «Yolo», un anillo con el porcentaje del contexto que ocupa
  la conversación (desde el último resumen). A partir del 75 % se pone en amarillo: es donde se
  resume sola antes de la siguiente ejecución. Pulsarlo abre un menú con el contexto (cuánto
  ocupa y cuántos mensajes van desde el último resumen), de qué está hecho («What fills it»: una
  barra por colores con tus mensajes, las respuestas, las herramientas, las skills y el resumen,
  cada una con su parte; bajo las herramientas y las skills, las que más ocupan por nombre; sin
  contar las instrucciones ni las descripciones de las herramientas, que van en cada petición), la **caché de prompts** (qué parte de la
  entrada de la última petición y de toda la sesión leyó el proveedor de su caché, que cobra a
  una fracción) y los tokens de la sesión. Su «Sum up now» la resume ya, dejando entera la última
  vuelta; los mensajes siguen a la vista y el chat marca dónde empieza el resumen. Si el
  resumen falla (un límite del proveedor, por ejemplo), la ejecución sigue y la línea bajo el campo
  lo dice, con el motivo, hasta la siguiente ejecución: si la conversación ya no cabe entera, que el
  modelo puede no ver los turnos más viejos (y al modelo también se le dice); si cabe, que aún no
  falta nada.
- **Línea de tiempo de la sesión**: al lado, un icono de lista con el número de pasos. Pulsarlo abre
  todos los pasos en orden: tus mensajes, las herramientas que usó el agente (en rojo las que
  fallaron), los cambios que propuso con sus líneas `+/−` y los resúmenes. Pulsar uno lleva la
  conversación hasta él.
- **Comentar los cambios**: en el panel de cambios, el «+» junto a una línea (o a las líneas
  seleccionadas) abre un comentario debajo. Los guardados se quedan ahí hasta que «Send to agent»
  los manda todos en un mensaje, con las líneas que citan, a la sesión que propuso el cambio (a su
  cola si está trabajando). Se van con su archivo al aceptarlo o rechazarlo.
- **Archivos cambiados**: sobre el composer, una línea dice cuántos archivos cambió la sesión, con
  las líneas añadidas y quitadas, y cuántos esperan revisión. Se despliega en una fila por archivo:
  los que escribió (desde cómo estaban antes de su primer cambio) y los que propuso y esperan en el
  panel de cambios. Pulsar uno abre su diff: en «Changes» si espera, en «Git» si ya está escrito.
- **Mencionar archivos con `@`**: escribe `@` y parte del nombre (`@client`, `@src/net`) y una
  lista sobre el composer ofrece los archivos del proyecto que coinciden: primero los que empiezan
  así, luego los que lo contienen en el nombre o en la ruta (y, si no hay ninguno, los que tienen
  esas letras en orden). ↑/↓ eligen, Enter, Tab o un clic ponen la ruta en lugar del `@…` sin
  enviar, y Escape cierra la lista. Sólo en sesiones de un workspace, que usan su lista de archivos.
- **Diagramas**: los bloques ```` ```mermaid ```` de las respuestas se dibujan en el chat (flujo,
  secuencia, estados, clases, ER, gantt, C4… 17 tipos), de forma nativa y sin navegador. Un
  diagrama ancho se reduce, o pasa a vertical, para caber en la columna.
- **Imágenes y enlaces en las respuestas**: una imagen que el agente enlaza (`![alt](ruta)`) y que
  es un archivo del proyecto se ve en el chat (PNG, JPEG, GIF, WebP, BMP o SVG); pulsarla la abre
  con la aplicación del sistema. Los enlaces `http`, `https` y `mailto` se abren en el navegador, y
  los que apuntan a un archivo del proyecto, con su aplicación. Clic derecho en una imagen:
  «Copy Image» y «Copy Image Address». Nada de fuera del proyecto se lee
  ni se abre, y las imágenes de internet no se descargan.
- **El agente ve imágenes**: `read_file` de un PNG, JPEG, GIF o WebP (hasta 5 MB) le pasa la imagen
  misma al modelo. Con Claude va dentro del resultado; con ChatGPT, en un mensaje justo detrás. Los
  servidores de Chat Completions (OpenAI con clave, locales) no la reciben, y el resultado lo dice.
  La imagen no se guarda con el historial ni se reenvía en turnos siguientes.
- **Volver atrás (checkpoints)**: el menú contextual de un mensaje tuyo tiene «Rewind to here…».
  Tras confirmar, la conversación vuelve a antes de ese mensaje, su texto vuelve al composer para
  retocarlo y reenviarlo, los cambios que esos turnos propusieron sin aceptar se rechazan y los
  archivos que Krampsta escribió desde entonces (aceptados o en modo yolo) vuelven a como estaban;
  los que creó, se borran. Un archivo que cambió después de que Krampsta lo escribiera se deja como
  está, y el composer lo avisa. Lo que cambiaron los comandos no se deshace. Las escrituras se
  guardan con la sesión, así que funciona también tras reiniciar.
- **Bifurcar (fork)**: «Fork from here» en el menú de un mensaje tuyo abre una sesión nueva con la
  conversación de antes y ese mensaje en el composer, para mandarlo de otra forma; `/fork` copia la
  conversación entera (lo que escribas tras `/fork` va a su composer). La sesión original y los
  archivos no cambian, y la nueva empieza sin tokens gastados ni modo yolo. Las imágenes del mensaje
  no se adjuntan otra vez: el composer lo avisa.
- **Páginas web**: con `fetch_url` el agente lee una página (`http`/`https`): documentación, una
  issue, una referencia de API. El HTML llega como texto (sin scripts), hasta 32 KB. Cada sitio
  pide permiso; «Always allow» guarda la regla `fetch_url:<sitio>` en `permissions.json`, sólo para
  ese sitio, y una regla `deny` lo prohíbe. Una redirección a otro sitio se para ahí, así que ese
  sitio también pregunta.
- **Navegador del agente**: con `browser_open` el agente abre una página en un Edge o Chrome real,
  sin ventana, que ejecuta JavaScript: el servidor de desarrollo del proyecto en `localhost`, una
  app, una página que se monta con scripts. Lee su texto y los elementos con los que puede actuar,
  numerados (`browser_read`), hace clic (`browser_click`), escribe en un campo (`browser_type`) y
  saca una captura de 1280×800 (`browser_screenshot`), que le llega como imagen. Con
  `browser_console` lee lo que la página dijo por su cuenta: los mensajes de consola, las
  excepciones (con dónde saltaron), los avisos y errores del navegador y las peticiones fallidas
  (un estado HTTP de error o una carga que no llegó), numerados y por páginas de 16 KB, así que
  puede pedir sólo lo nuevo desde su última lectura. Abrir una página,
  hacer clic y escribir piden permiso; leer, la consola y capturar, no. «Always allow» guarda la regla con el
  nombre de la herramienta (`browser_open`, para cualquier página) y `deny` la prohíbe. El navegador
  usa un perfil nuevo y temporal (no tiene tus sesiones iniciadas), arranca la primera vez que se
  usa y se cierra con Krampsta. Busca Edge o Chrome donde se instalan; `KRAMPSTA_BROWSER` elige
  otro ejecutable basado en Chromium.
- **Terminal**: la vista «Terminal» del panel derecho (icono de consola, `Ctrl+`` o `líder x`)
  abre tu shell (PowerShell en Windows, `$SHELL` en el resto) en la carpeta del proyecto, en un
  pseudoterminal real: colores, programas a pantalla completa, historial hacia atrás con la rueda.
  Haz clic en ella para escribir. Arrastra para seleccionar (doble clic: una palabra; triple: la
  línea); `Ctrl+C` copia la selección y, sin selección, interrumpe; `Ctrl+Shift+C` sólo copia y
  `Ctrl+V` pega. Con + abres otra, en
  pestañas. Es tuya: lo que ejecutas no pide permiso y el agente no lo ve.
- **Plan visible**: en una tarea de varios pasos, el agente lleva un plan con `update_plan` y el
  chat lo muestra como una lista: lo hecho, lo que está haciendo y lo que queda, actualizada en
  cada paso. No necesita permiso ni toca archivos.
  Mientras trabaja o quedan pasos, una pastilla arriba de la conversación dice «Plan 2/4 · el paso
  en curso»; al pulsarla despliega todos los pasos. Desaparece al terminar o al escribir otra cosa.
- **Preguntas del agente**: cuando necesita que decidas algo (entre dos caminos, un dato que falta,
  confirmar algo difícil de deshacer), el agente pregunta con `ask_user` y espera: un diálogo
  muestra la pregunta con sus opciones, y puedes elegir una, escribir tu propia respuesta o
  saltarla (Escape); si la saltas, sigue con su mejor criterio y dice qué supuso. La pregunta y tu
  respuesta quedan en la conversación. También pregunta en modo yolo, que sólo contesta permisos.
- **Modo yolo**: el interruptor «Yolo» sobre el composer lo activa en esa sesión, que lo recuerda
  entre arranques. Mientras está activo, lo que pediría permiso (comandos, herramientas MCP, leer
  un archivo de secretos) se permite sin preguntar, y los cambios de `edit_file` se escriben al
  momento, sin revisión; siguen viéndose en el chat y en el panel de cambios, y se deshacen con
  git. Las reglas `deny` de `permissions.json` siguen ganando, y `commands.log` apunta «yolo mode»
  como quien lo permitió. Un aviso bajo el composer recuerda que está activo.
- **Otras máquinas**: «Add a machine…» en la paleta añade una por `ssh` (`usuario@host`, un
  alias de `~/.ssh/config`) que tenga `krampsta-server` instalado; la sección «Machines» de la
  sidebar muestra si conecta y las sesiones que guarda, por carpeta. El «+» de una máquina empieza
  una sesión en la carpeta de allí que se elija. Pulsar una sesión la abre en una
  pestaña: se le escribe, se aprueba y se responde como a una de aquí, con los proveedores y
  modelos de esa máquina, y sus cambios se aceptan sobre el composer y se escriben allí.
  `docs/remote.md` lo cuenta.
- **Servidores MCP**: los de `mcp.json`, en la carpeta de configuración (`%APPDATA%\krampsta`
  en Windows), con el formato `mcpServers` de Claude Desktop, Claude Code o Cursor: un archivo
  de cualquiera de ellos sirve tal cual. Por stdio (`command`, `args`, `env`) o por HTTP
  (`"type": "http"`, `url`, `headers`); `"disabled": true` lo deja sin arrancar. Conectan en
  segundo plano al abrir Krampsta y sus herramientas, `mcp__<servidor>__<herramienta>`, entran en
  las ejecuciones siguientes, también sin carpeta abierta. Cada llamada sigue las reglas de
  herramientas de `permissions.json` (`"tools": {"allow": ["mcp__github__get_*"], "deny": […]}`:
  un nombre o un prefijo con `*`; `deny` gana) y, sin regla, pide permiso; «Always allow» guarda
  la regla para esa herramienta. Ajustes muestra cada servidor: conectado con sus herramientas,
  conectando, fallido con el motivo, o desactivado; desde ahí se añaden (comando o URL, con su
  entorno o sus cabeceras), se encienden y apagan y se quitan, al momento y sin reiniciar: el
  archivo se actualiza tocando sólo esa entrada. Un servidor por stdio sólo hereda las
  variables básicas del sistema más las suyas, nunca las claves de Krampsta.
  ```json
  {"mcpServers": {
    "everything": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-everything"]},
    "docs": {"type": "http", "url": "https://example.com/mcp", "headers": {"Authorization": "Bearer …"}}
  }}
  ```
- **Coste y uso**: la barra muestra los tokens de la sesión y, con precio, lo que costaron. En
  Settings › Prices pones el precio por millón de tokens de cada modelo de pago (ninguno viene de
  serie), y Settings › Usage suma todas las sesiones: tokens y coste por día (los últimos 30) y por
  proyecto. Los días cuentan desde esta versión; las sesiones anteriores suman sólo por proyecto.
  Si algún modelo usado no tiene precio, el coste dice la parte conocida («$1.80 + no price»).
  Los tokens que gasta escribir un mensaje de commit también cuentan, en su proyecto y su día.
- **Aviso en segundo plano**: si una ejecución termina o un comando pide permiso con la ventana
  detrás, el botón de la barra de tareas parpadea y cuenta las sesiones que te esperan (en macOS,
  el número sale en el Dock); al volver a la ventana se apaga. Además sale una notificación del
  sistema con el título de la sesión y qué pasa («Finished.», «Waiting for your permission.»,
  «Failed: …»); pulsarla trae la ventana. En Windows, Krampsta se registra para notificaciones en
  tu usuario al arrancar (`HKEY_CURRENT_USER\Software\Classes\AppUserModelId\dev.krampsta.Krampsta`).
- **Sonido**: un aviso corto (dos notas suaves) acompaña a lo anterior. En Settings › Sounds:
  «Off», «Behind» (por defecto, sólo con la ventana detrás) o «Always» (también delante, salvo
  una ejecución que paraste tú). Se guarda con los ajustes.
- **Corrector ortográfico** en el composer: el del sistema marca una palabra mal escrita cuando el
  cursor la deja, y su menú ofrece sugerencias.
- **Tamaño de la interfaz**: `Ctrl+=` / `Ctrl++` agrandan y `Ctrl+-` achica toda la ventana (texto,
  márgenes e iconos) en pasos del 10 %, del 80 % al 150 %; `Ctrl+0` vuelve al 100 %. También en
  la paleta, se puede cambiar en `keymap.json` (`zoom_in`, `zoom_out`, `zoom_reset`) y se guarda
  con los ajustes.
- **Ancho de la conversación**: en Settings › Conversation width, «Reading» (por defecto) deja la
  conversación y el composer en una columna centrada de 820 pt, y «Full» les da todo el panel.
  Se guarda con los ajustes.
- **Responsive**: al estrechar la ventana se pliegan los paneles laterales (primero el de
  cambios, después la sidebar) y vuelven a abrirse al ensancharla.
- Atajos: `Ctrl+N`/`⌘N` nueva sesión, `Ctrl+Shift+B`/`⇧⌘B` sidebar, `Ctrl+J`/`⌘J` cambios,
  `Ctrl+,`/`⌘,` ajustes, `Ctrl+Shift+F`/`⇧⌘F` buscar sesiones, `Ctrl+W`/`⌘W` cerrar la pestaña,
  `Ctrl+Shift+T`/`⇧⌘T` reabrir lo último cerrado (una pestaña o la carpeta de un workspace; vuelve
  en pantalla), `Enter` enviar, `Shift+Enter` nueva línea. `Ctrl+K`/`⌘K` abre la **paleta de comandos**: escribe parte del nombre de un comando o de
  una sesión; las flechas eligen, Enter lo ejecuta y Escape la cierra.
- **Abrir cualquier sesión**: `Ctrl+Shift+O` (o líder y `r`) lista sólo las sesiones, de todos los
  proyectos, la última usada primero, con su carpeta, el día que se usó por última vez y cuántos
  mensajes tiene. Si su carpeta está cerrada, la abre como workspace y luego muestra la sesión.
- **Tecla líder y atajos propios**: `Ctrl+Space` (`⌥Space` en macOS, donde `⌘Space` es Spotlight) y después una tecla ejecuta un
  comando sin soltar el teclado: `n` nueva sesión, `a` la vista «Agents», `y` el siguiente agente
  que espera, `t` reabrir lo cerrado, `g` Git, `e` Files, `p`
  la paleta… Al pulsarla aparece una tarjeta con las teclas posibles; Escape la cancela, y la tecla
  que sigue nunca se escribe en el composer. Los atajos se cambian en `keymap.json`, junto a
  `settings.json` (`%APPDATA%\krampsta` en Windows, `~/.config/krampsta` en Linux,
  `~/Library/Application Support/krampsta` en macOS), que sólo lista lo que cambia:

  ```json
  {
    "leader": "Ctrl+Space",
    "bindings": { "Ctrl+P": "palette", "leader x": "close_tab", "Ctrl+J": null }
  }
  ```

  `Ctrl` es `⌘` en macOS; `null` deja la tecla sin nada. Los comandos: `new_session`,
  `open_folder`, `palette`, `search_sessions`, `toggle_sidebar`, `toggle_panel`, `show_changes`,
  `show_git`, `show_files`, `split`, `close_tab`, `reopen`, `settings`, `theme_dark`,
  `theme_light` y `theme_system`. Se lee al arrancar; lo que no entiende lo dice bajo el
  composer y usa el resto. La paleta muestra el atajo de cada comando tal como quedó.

| Running | Completed | Failed |
| --- | --- | --- |
| ![](assets/screenshots/running.png) | ![](assets/screenshots/completed.png) | ![](assets/screenshots/failed.png) |
| **Settings** | **Light** | **Ventana estrecha** |
| ![](assets/screenshots/settings.png) | ![](assets/screenshots/light.png) | ![](assets/screenshots/narrow.png) |

## Arquitectura

```text
krampsta/
├── Cargo.toml              workspace, Rune fijado a un commit + [patch.crates-io]
├── rust-toolchain.toml     1.99.1 (la misma que Rune)
├── crates/
│   ├── krampsta-core/         dominio puro: Session, Message, AgentStatus, AgentEvent, ToolCall…
│   ├── krampsta-agent/        contrato AgentEngine, AgentHost (runtime async) y MockAgent
│   ├── krampsta-browser/      navegador del agente: Edge o Chrome sin ventana, por CDP
│   ├── krampsta-providers/    motores reales: HTTP + SSE (reqwest) y OpenAI/compatibles
│   │   └── tests/          servidor HTTP falso que reproduce streams grabados
│   ├── krampsta-mcp/          cliente MCP (SDK `rmcp`): servidores por stdio y por HTTP
│   ├── krampsta-store/        historial: cada sesión en un JSON, escrito en un hilo propio
│   ├── krampsta-terminal/     terminal del usuario: su shell en un PTY, con alacritty_terminal
│   ├── krampsta-tools/        herramientas del agente: read_file, list_files, search, edit_file,
│   │                       run_command, y las reglas de permisos
│   ├── krampsta-ui/           estado de la UI, tema, vistas y componentes Rune/rune-kit
│   │   └── tests/ui.rs     pruebas de interacción con el Runtime headless de Rune
│   └── krampsta-app/          binario `krampsta`: elige el motor y arranca la app
├── scripts/                snapshots.sh, send-message.json (script headless)
└── assets/screenshots/     capturas de referencia generadas headless
```

```text
krampsta-app ──▶ krampsta-ui ─────────▶ krampsta-agent ──▶ krampsta-core
krampsta-app ──▶ krampsta-providers ──▶ krampsta-agent
krampsta-app ──▶ krampsta-tools ──────▶ krampsta-agent
krampsta-app ──▶ krampsta-store ──────▶ krampsta-agent
krampsta-app ──▶ krampsta-browser ────▶ krampsta-agent
krampsta-app ──▶ krampsta-terminal ───▶ krampsta-agent
       (krampsta-ui, krampsta-providers y krampsta-store también usan krampsta-core)
          (Rune y rune-kit sólo en krampsta-ui y krampsta-app)
```

- **krampsta-core** no depende de Rune ni de ningún proveedor. `Session::apply(&AgentEvent)` es la
  máquina de estados que pliega los eventos de una ejecución en la sesión; los eventos de una
  ejecución obsoleta (p. ej. una cancelada que sigue hablando) se ignoran.
- **krampsta-agent** define `AgentEngine` (objeto `Arc<dyn AgentEngine>`, futuro `Send`),
  `RunContext` (emitir texto/herramientas, token de cancelación, `sleep` cancelable) y
  `AgentHost`, que posee un runtime **tokio** creado perezosamente, lanza ejecuciones, garantiza
  `Started` + exactamente un evento terminal (incluso si el motor hace *panic*) y entrega los
  eventos por un canal más un `Notifier` (`Arc<dyn Fn() + Send + Sync>`).
- **krampsta-ui**: `KrampstaApp` es todo el estado. En `AppSpec::setup` el `Waker` de Rune se instala
  como notificador; cuando llega un evento, Rune ejecuta `poll`, que llama a `KrampstaApp::pump`.
  El hilo gráfico nunca bloquea y las vistas son funciones puras del estado (sin I/O).
- **krampsta-app** sólo cablea: `rune::App::new(krampsta_ui::spec()).init(|| KrampstaApp::new(catalog()))`,
  con el `Catalog` de `krampsta-providers`. La UI sólo conoce el contrato `EngineCatalog` de
  `krampsta-agent`: lista los proveedores, pide sus modelos en segundo plano y cambia de motor.
- **krampsta-providers**: `sse` (parser incremental de `text/event-stream`), `http` (petición
  cancelable: cancelar suelta la respuesta y cierra la conexión; errores legibles para 401/403,
  429, red y *timeouts*), `OpenAiEngine` (Chat Completions con streaming), `list_models`
  (`GET /models`) y `Catalog`. Cada motor hace el bucle del agente: pide, ejecuta las
  herramientas que pida el modelo (a la vez si son varias) y le devuelve los resultados, hasta
  una respuesta sin llamadas (tope de 50 pasos).
- **krampsta-tools**: `Workspace` implementa el `Toolbox` de `krampsta-agent` sobre la carpeta
  del proyecto, con los crates de ripgrep: recorrido que respeta `.gitignore` y búsqueda en
  paralelo con detección de binarios. Cada herramienta lee sólo lo necesario, pone tope a su
  salida y se detiene al cancelar. Peor caso medido (764 MB, 31 495 archivos, sin
  coincidencias): ~340 ms, a la par que `rg`.
- **krampsta-mcp**: cliente MCP sobre el SDK oficial (`rmcp`). `McpClient::connect` arranca un
  servidor como proceso (stdio; árbol que se mata entero, sin consola, y el final de su stderr
  explica por qué no arrancó) o lo alcanza por Streamable HTTP (cabeceras y token Bearer);
  `tools` lista sus herramientas y `call` las llama, cancelable y con la respuesta recortada.
  `config` lee `mcp.json`; `McpServers` los conecta en segundo plano y `ToolSet` junta sus
  herramientas con las del proyecto en el registro del agente.
- **krampsta-store**: `FileStore` implementa el `SessionStore` de `krampsta-agent`. Guarda cada
  sesión en `<carpeta de datos>/krampsta/sessions/<id>.json` (en Windows, `%APPDATA%`). La UI
  sólo encola; un hilo escribe, junta los guardados repetidos de una sesión y renombra un
  temporal sobre el archivo para que un cierre a medias no lo corrompa. Se guarda al enviar, al
  terminar cada herramienta y al acabar la ejecución, nunca por palabra. Las ejecuciones
  headless no guardan nada. Al arrancar, `setup` pide el historial (`SessionStore::load`); el
  mismo hilo lo lee y despierta la ventana, y `poll` pone las sesiones guardadas bajo las
  abiertas: el primer frame no espera al disco. Los ajustes (`Prefs` de la UI) van a
  `<carpeta de configuración>/krampsta/settings.json` por el mismo hilo; se leen antes del primer
  frame (un archivo pequeño) para que la ventana abra como se dejó.

## Requisitos

- Rust **1.99.1** (lo instala `rustup` automáticamente gracias a `rust-toolchain.toml`).
- Git.
- **Windows**: toolchain MSVC (`x86_64-pc-windows-msvc`, la de rustup por defecto) con las
  *Visual Studio C++ Build Tools*. Con la toolchain GNU hacen falta las binutils de MinGW-w64
  (ver el README de Rune).
- **macOS**: Xcode Command Line Tools.
- **Linux**: `libxkbcommon-dev libwayland-dev` para compilar (Debian/Ubuntu); para ventanas,
  `libxkbcommon-x11-0`, y sin GPU física un driver Vulkan por software (`mesa-vulkan-drivers`).
  Las capturas `--snap` no necesitan display.

## Instalación y ejecución

```bash
git clone <este repositorio> krampsta && cd krampsta
cargo run -p krampsta-app             # abre la ventana (binario: target/debug/krampsta)
cargo run -p krampsta-app -- ~/code/x  # con ~/code/x como proyecto (sin argumento: la carpeta actual;
                                      # en la app, el botón de carpeta de «Workspaces» o Ctrl+O abre otra más)
cargo run -p krampsta-app --release   # versión optimizada
```

La primera compilación descarga y compila Rune (varios minutos).

### Elegir el proveedor

El proveedor y el modelo se eligen dentro de la app, bajo el composer o en *Settings*. Los
modelos se leen del propio servidor (`GET /v1/models`). Los proveedores disponibles son:

| Proveedor | Servidor | Necesita |
| --- | --- | --- |
| OpenAI | `https://api.openai.com/v1` | una clave: *Settings › API keys*, o `OPENAI_API_KEY` |
| Anthropic (Claude) | `https://api.anthropic.com/v1` (otro con `ANTHROPIC_BASE_URL`) | una clave: *Settings › API keys*, o `ANTHROPIC_API_KEY` |
| ChatGPT | el backend de Codex de tu cuenta (API Responses) | tu plan de ChatGPT: *Settings › Accounts › Sign in* |
| GitHub Copilot | la API de Copilot de tu cuenta | tu suscripción: *Settings › Accounts › Sign in* |
| OpenAI-compatible | `OPENAI_BASE_URL` (sólo aparece si está definida) | `OPENAI_API_KEY`, si el servidor la pide |
| llama.cpp | `http://127.0.0.1:9931/v1` (el puerto de `llama-menu.bat`; otro con `LLAMA_CPP_URL`) | `llama-server` en marcha |
| Ollama | `http://localhost:11434/v1` | Ollama en marcha |
| LM Studio | `http://localhost:1234/v1` | el servidor de LM Studio en marcha |
| Simulated | el `MockAgent` | nada |

Las claves nunca van al repositorio. Las de OpenAI y Anthropic se guardan desde *Settings › API
keys* en el llavero del sistema (entradas `openai-api-key` y `anthropic-api-key`) y mandan sobre
`OPENAI_API_KEY` y `ANTHROPIC_API_KEY`; sin clave guardada se usa la variable. Las demás se leen
del entorno. Con Claude, el razonamiento sale plegado en el chat (un resumen), el esfuerzo se elige
junto al modelo (`low` a `max`), las imágenes pegadas llegan al modelo y el prefijo de cada petición
se cachea. Si un clasificador de seguridad rechaza una petición a Opus 5.5, Opus 5, Sonnet 5.5 o
Fable 5.1/5.2, la API la repite con el modelo que elige para ese caso (`fallbacks: "default"`). Las cuentas (ChatGPT, Copilot) se inician en la app
con un código de dispositivo: Krampsta muestra el código, abre la página y guarda la sesión en el
llavero del sistema (Administrador de credenciales en Windows). Elegir en el selector un proveedor
de cuenta sin sesión abre el inicio de sesión. Con ChatGPT, bajo los selectores sale cuánto llevas
gastado de tu plan (`5h 23% · wk 82%`: la ventana de 5 horas y la semanal; ámbar desde el 75 %,
rojo desde el 90 %) y, al pasar el ratón, cuándo se reinicia cada una. Se consulta al elegirlo,
tras cada ejecución y cada 10 minutos. Para elegir lo que sale seleccionado al
abrir: `KRAMPSTA_PROVIDER` (`openai`, `anthropic`, `chatgpt`, `copilot`, `custom`, `llamacpp`, `ollama`, `lmstudio` o `mock`) y
`KRAMPSTA_MODEL`. Con llama.cpp el desplegable muestra el nombre del `.gguf` cargado.
Sin nada definido, arranca con el simulado. Con Ollama, por ejemplo:

```bash
ollama pull qwen3:4b
cargo run -p krampsta-app        # y elige Ollama › qwen3:4b bajo el composer
```

## Tests y comprobaciones

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Si estás modificando Krampsta desde la propia app, ejecuta `cargo self-test` desde la raíz.
Compila y prueba el workspace en `target/self-test`, sin reemplazar el ejecutable de desarrollo
abierto desde `target/debug`. Aplica antes los cambios que quieras probar: Cargo solo lee el disco.
Si solo quieres compilar la app o probar las herramientas, usa un destino alternativo:

```bash
cargo build -p krampsta-app --target-dir target/validation
cargo test -p krampsta-tools --target-dir target/validation
```

- `krampsta-core`: transiciones de sesión (envío, streaming, fallo, cancelación, eventos obsoletos).
- `krampsta-agent`: el host enmarca cada ejecución, convierte errores y *panics* en `Failed`,
  notifica cada evento; el mock llama herramientas, falla con `/fail` y se cancela rápido.
- `krampsta-providers`: parser SSE (eventos partidos, UTF-8 a medias, `
`), errores HTTP y, contra
  un servidor falso, streaming grabado, 401, 429, error dentro del stream, servidor caído y que
  cancelar cierra la conexión.
- `krampsta-ui` (unitarias): enviar/recibir con el mock real, plegado responsive de paneles y el
  selector (lista de modelos que llega, primer modelo, recordar el último, servidor caído, sin clave).
- `krampsta-ui/tests/ui.rs`: la vista real en el `Runtime` headless de Rune, con clics y teclado:
  componentes presentes, crear/seleccionar sesiones, escribir en el composer, Enter y botón de
  enviar, estados running → completed/failed/cancelled, panel de cambios, ajustes y que el
  layout no se salga de la ventana ni se solape a 760×520, 1000×700, 1200×800 y 1680×1050.

## Capturas headless y árbol de elementos

Las builds de depuración aceptan siempre las herramientas de Rune; en release, compila con
`--features tooling`.

```bash
cargo run -p krampsta-app -- --snap krampsta.png --size 1200x800 --scale 1
cargo run -p krampsta-app -- --tree krampsta-tree.json
cargo run -p krampsta-app -- --list-scenes
cargo run -p krampsta-app -- --snap running.png --scene running        # escenas deterministas
cargo run -p krampsta-app -- --script scripts/send-message.json --snap send.png --at mark:end
cargo run -p krampsta-app --release --features tooling -- --snap krampsta.png
bash scripts/snapshots.sh            # regenera assets/screenshots/
```

Escenas: `light`, `empty`, `draft`, `running`, `completed`, `failed`, `cancelled`, `settings`,
`changes-hidden`, `sidebar-hidden`, `provider-picker`, `model-picker`, `model-error`, `signed-in`,
`sign-in`. Para tamaños estrechos usa `--at 1.0`: los paneles se pliegan
tras el primer layout. Todos los elementos importantes tienen claves estables con el prefijo
`krampsta-` (ver `crates/krampsta-ui/src/keys.rs`), útiles en scripts (`"key": "krampsta-composer"`) y
en el árbol JSON.

## Actualizar Rune de forma segura

Rune es pre-release: se fija **un único commit** de la rama `dev` (que nunca se reescribe).
Commit actual: **`44ca45e882efaaf1c73add90af9e0ef26294b344`**.

1. `git ls-remote https://github.com/anomalyco/rune refs/heads/dev` → nuevo SHA.
2. Lee el `Cargo.toml` raíz de Rune **en ese SHA**: la tabla `[patch.crates-io]` (hoy `winit`,
   `parley_engine`, `wgpu-hal`, `naga` y `sctk-adwaita`) y su `rust-toolchain.toml`.
3. En el `Cargo.toml` de Krampsta sustituye el SHA en `rune`, `rune-kit` **y en cada parche**
   (todos iguales); añade o quita parches según la lista de Rune. Cargo no hereda los
   `[patch]` de una dependencia. Ajusta `rust-toolchain.toml` si Rune cambió de versión.
4. Revisa el `CHANGELOG.md` de Rune por cambios incompatibles.
5. `cargo update -p rune -p rune-kit`. Si Cargo avisa de un parche «not used in the crate graph»,
   el `Cargo.lock` tiene una versión más nueva de crates.io: fíjala a la del parche
   (`cargo update -p naga@<lock> --precise <parche>`). Después todas las comprobaciones de arriba más
   `bash scripts/snapshots.sh`; compara las capturas con las anteriores.
6. Versiona `Cargo.lock` junto al cambio.

## Próximos hitos

1. **Proveedores reales** detrás de `AgentEngine` (hecho): OpenAI y compatibles, Anthropic,
   ChatGPT y GitHub Copilot, claves en el llavero, selector de modelo y esfuerzo, tokens por sesión.
   Google, aplazado (sólo admite clave de API, sin cuenta).
2. **Herramientas**: lectura de archivos, búsqueda, edición con diff propuesto → aceptado en el
   panel de cambios; ejecución de comandos con **sistema de permisos** y sandbox.
3. **Persistencia** de sesiones (fuera del hilo gráfico) y apertura de un proyecto/carpeta.
4. **MCP**: cliente de servidores MCP como fuente de herramientas.
5. Árbol de archivos del proyecto (`rune-kit` `Tree`/`FileTree`), panel de diff real con
   `git diff`, renombrar/borrar sesiones, búsqueda, menú contextual.
6. Indexación de repositorios grandes, empaquetado e instaladores por plataforma.

## Licencia

MIT.
