# Máquinas remotas

Cómo trabaja Krampsta con agentes que corren en otra máquina (un servidor de compilación, una
VM, un PC Linux sin nadie delante). Este documento define el protocolo (`krampsta-remote`); el
servidor (`krampsta-server`) y la sección «Machines» de la sidebar se describen aquí a medida
que se hacen.

## La idea

Un **servidor** en la otra máquina es el dueño de sus sesiones: arranca los agentes allí, sobre
sus carpetas y con las claves de sus proveedores, y los guarda en su historial. Siguen trabajando
aunque Krampsta se cierre o se corte la conexión. Krampsta es un **cliente**: muestra las
sesiones de esa máquina y decide por la persona (aprobar un comando, responder una pregunta,
escribir un cambio propuesto).

- **Conexión**: por SSH, sin abrir puertos. Krampsta lanza
  `ssh -T -o BatchMode=yes usuario@host krampsta-server stdio` y habla por sus tuberías.
  `stdio` es un puente: se conecta al servidor de esa cuenta por un socket local, y lo arranca si
  no hay ninguno, de modo que el servidor sobrevive al SSH. Valen las claves, el agente, el
  `~/.ssh/config` y el `known_hosts` de la persona; con `BatchMode` un inicio de sesión que
  pediría contraseña falla con su motivo en vez de quedarse esperando.
- **Credenciales**: las de la máquina remota (su llavero o su entorno). Las de este ordenador
  nunca viajan.
- **Qué se ve**: la conversación de cada sesión, sus aprobaciones, preguntas y cambios
  propuestos. Files, Git y el terminal siguen siendo de las sesiones locales.

## El protocolo

Una línea JSON por mensaje (`\n`), UTF-8, de como mucho 64 MB (`MAX_LINE`: una foto lleva sus
imágenes dentro). Los mensajes se distinguen por `type`; los eventos de una ejecución, por
`kind`. El cliente habla primero.

```mermaid
sequenceDiagram
  participant App as Krampsta
  participant Server as krampsta-server
  App->>Server: {"type":"hello","version":2,"client":"Krampsta 0.1.0"}
  Server-->>App: {"type":"hello","version":2,"server":"0.1.0","machine":"buildbox"}
  App->>Server: {"type":"list","id":"l1"}
  Server-->>App: {"type":"sessions","id":"l1","sessions":[…]}
  App->>Server: {"type":"open","id":"o1","folder":"~/code/app"}
  Server-->>App: {"type":"opened","id":"o1","session":7}
  App->>Server: {"type":"attach","id":"a1","session":7}
  Server-->>App: {"type":"snapshot","id":"a1","session":{…},"pending":[…]}
  App->>Server: {"type":"prompt","id":"p1","session":7,"text":"Fix the tests","selection":{"provider":"openai"}}
  Server-->>App: {"type":"started","id":"p1","run":3}
  loop while it runs
    Server-->>App: {"type":"event","session":7,"event":{"kind":"text_delta","run":3,"text":"…"}}
  end
  Server-->>App: {"type":"event","session":7,"event":{"kind":"approval_requested","run":3,"call":"c1",…}}
  App->>Server: {"type":"approve","session":7,"run":3,"call":"c1","decision":"once"}
  Server-->>App: {"type":"event","session":7,"event":{"kind":"completed","run":3}}
```

### Del cliente al servidor (`ClientMsg`)

| `type` | Campos | Respuesta |
| --- | --- | --- |
| `hello` | `version`, `client` | `hello`, o `error` y cierra |
| `list` | `id` | `sessions` |
| `open` | `id`, `folder` (ruta de la otra máquina), `title?` | `opened` |
| `folders` | `id`, `path` (entera, o desde `~`) | `folders`, o `error` si no se puede leer |
| `attach` | `id`, `session` | `snapshot`, y luego sus `event` |
| `detach` | `session` | — (el agente sigue) |
| `prompt` | `id`, `session`, `text`, `images?`, `selection` {`provider`, `model?`, `effort?`}, `command?` | `started` {`run`} |
| `steer` | `id`, `session`, `text` | `done`, o `error` si no trabaja |
| `cancel` | `session` | su evento `cancelled` |
| `approve` | `session`, `run`, `call`, `decision` (`deny`, `once`, `always`) | el evento siguiente |
| `reply` | `session`, `run`, `call`, `answer?` (sin él: la cerró) | el evento siguiente |
| `write` | `id`, `session`, `path`, `expected?`, `content` | `done`, o `error` sin escribir |
| `discard` | `session`, `path` (rechaza el cambio propuesto a ese archivo) | — |
| `set_yolo` | `session`, `on` | — |
| `close` | `id`, `session` | `done` |
| `providers` | `id` | `providers` |
| `models` | `id`, `provider` | `models`, o `error` si no se pueden listar allí |

### Del servidor al cliente (`ServerMsg`)

| `type` | Campos |
| --- | --- |
| `hello` | `version`, `server` (su versión), `machine` (su nombre) |
| `sessions` | `id?`, `sessions`: [{`session`, `title`, `folder?`, `status`, `waiting?`, `preview?`}] |
| `opened` | `id`, `session` |
| `folders` | `id`, `path` (entera), `parent?`, `folders`: [{`name`, `path`}], `more` (las que no caben en la lista) |
| `snapshot` | `id?`, `session` (la sesión entera), `pending` (lo que espera a la persona) |
| `event` | `session`, `event` (uno de `AgentEvent`, por `kind`) |
| `started` | `id`, `run` |
| `done` | `id` |
| `providers` | `id`, `providers`: [{`id`, `label`, `default_model?`, `missing?`, `reasoning_effort`, `images`, `kind` (`local`, `cloud`, `account`, `simulated`)}] |
| `models` | `id`, `provider`, `models`: [{`name`, `efforts?`: [{`effort`, `description?`}]}] |
| `error` | `id?`, `message` (para leerla la persona; sin `id`, la conexión termina) |

### Reglas

- **Ids**: el cliente pone el `id` de cada petición que espera respuesta, y el servidor lo repite.
  Lo que una sesión hace sola (sus eventos, la lista que cambia) llega sin `id` a todos los
  clientes que la siguen.
- **La foto y los eventos**: `snapshot` lleva la sesión como la tiene el servidor, con la
  ejecución que sigue (`active_run`) y el id de su siguiente mensaje (`next_message`). El cliente
  la reconstruye (`WireSession::into_session`) y aplica los eventos que siguen con
  `Session::apply`, igual que con un motor local: los dos lados numeran los mensajes igual, así
  que un `compacted` que nombra un mensaje cae en el mismo sitio. Sin `id`, el servidor la empuja
  a cada cliente que sigue la sesión cuando recibe un `prompt`: el mensaje de la persona no va en
  ningún evento.
- **Lo pendiente**: las aprobaciones y preguntas abiertas y los cambios propuestos sin escribir
  no forman parte de la sesión; `pending` los trae como los eventos que los pidieron.
- **Decisiones**: la primera respuesta, de cualquier cliente, gana. `yolo` nunca viene de un
  cliente: el modo yolo de una sesión lo aplica el servidor.
- **Escribir**: un cambio aceptado se escribe con `write`, que comprueba que el archivo sigue
  como se propuso (`expected`), igual que `Toolbox::write` en local.
- **Rutas**: `folder` es una ruta de la otra máquina, escrita como ella la escribe; el cliente
  nunca la usa como ruta propia (una sesión remota no tiene `project` aquí).
- **Versiones**: `VERSION` sube sólo cuando un lado antiguo no podría leer un mensaje; un campo
  opcional o un mensaje que el otro puede ignorar no la sube. Con otra versión, el servidor
  contesta `error` («update the older one») y cierra.

## El servidor (`krampsta-server`)

Un binario sin ventana (`crates/krampsta-server`), con dos órdenes:

- `krampsta-server run [--data DIR]`: el dueño de las sesiones de la cuenta. Un solo hilo (`Hub`)
  recibe en orden los mensajes de los clientes, las conexiones que llegan o se van y los avisos
  del `AgentHost`; tiene las sesiones, las herramientas de cada carpeta (un `Workspace`, abierto
  una vez y compartido por sus sesiones) y el catálogo de proveedores de esa máquina (sus claves,
  de su entorno o su llavero). Guarda el historial en `DIR/history` con `FileStore` y lo lee al
  arrancar. Escucha en un puerto de 127.0.0.1 y escribe en `DIR/endpoint.json` el puerto y un
  token aleatorio, legible sólo por la cuenta; una conexión empieza por `{"token":"…"}` y luego
  habla el protocolo. Un solo camino en los tres sistemas (un socket Unix no vale en Windows).
  Si ya hay uno en marcha para `DIR`, sale sin hacer nada. Lo que cuenta va a su stderr y a
  `DIR/server.log`.
- `krampsta-server stdio [--data DIR]`: el puente que lanza `ssh`. Se conecta al servidor de
  `DIR` (lo arranca si no contesta, y espera hasta 10 s a que escuche), da el token y copia su
  stdin allí y las líneas del servidor a su stdout. Si no puede, lo dice como `error` del
  protocolo en su stdout, donde lee Krampsta. El servidor que arranca no hereda nada del puente:
  en Windows se lanza con `Start-Process` (por el shell, que no pasa handles; un hijo directo se
  quedaría con las tuberías de `ssh` y la sesión no terminaría nunca); en Linux y macOS, en su
  propio grupo de procesos.
- `DIR` por defecto: la carpeta de datos local de la cuenta, `krampsta/server`.

Lo que hace con cada mensaje:

- **`prompt`**: monta el motor del proveedor y el modelo pedidos (el del proveedor por defecto si
  no dice cuál; si a ese proveedor le falta la clave en esa máquina, lo dice), añade el mensaje a
  la sesión y arranca la ejecución con las herramientas de su carpeta, como la ventana. Con
  `command`, el texto es un comando del usuario (no pregunta, porque lo escribió él).
- **`folders`**: lee la carpeta en un hilo aparte (`folders.rs`; un disco lento no para el servidor)
  y manda hasta 300 carpetas por nombre, sin archivos ni ocultas.
- **`models`**: pide la lista al catálogo de esa máquina en el `AgentHost` (sin esperar en su
  hilo) y la manda, con los esfuerzos de cada modelo, a todos los que la pidieron mientras
  llegaba; si no se puede leer, `error` con el motivo.
- **Lo que pregunta** (`approval_requested`, `question_asked`) y **los cambios propuestos**
  (`change_proposed`) se guardan como pendientes hasta que se responden, se escriben (`write`)
  o se descartan (`discard`); al terminar una ejecución, sus preguntas dejan de esperar, pero sus
  cambios no. Una propuesta nueva para el mismo archivo sustituye a la anterior.
- **Yolo**: con él encendido, el servidor permite lo que preguntaría (como `Decision::Yolo`) y
  escribe los cambios en cuanto llegan; al encenderlo, hace lo mismo con lo que ya esperaba.
- **Clientes**: cada uno tiene una cola de 256 líneas; uno que se queda atrás se corta sin que
  los demás esperen. Un cliente que manda algo ilegible, o algo antes del `hello`, recibe el
  motivo y se cierra después de leerlo.
- **Historial**: se guarda al abrir una sesión, al terminar cada paso y al acabar cada ejecución,
  como en la ventana.

Probarlo a mano, en una carpeta de prueba:

```sh
printf '%s\n' '{"type":"hello","version":2,"client":"a mano"}' '{"type":"list","id":"l"}' \
  | krampsta-server stdio --data /tmp/krampsta-server
```

### Windows

Un Windows sirve como máquina a la que llegar, pero el servidor está pensado para Linux y macOS:
el OpenSSH de Windows mete los procesos de cada sesión en un *job* que puede matarlos al cerrarla,
así que en Windows no hay garantía de que el servidor siga vivo cuando no hay nadie conectado.

## La sección «Machines»

En la sidebar, bajo los workspaces, en cuanto hay una máquina: «Add a machine…» en la paleta (o
el «+» de la sección) pide su dirección, como la toma `ssh`: `usuario@host`, `host:puerto`,
`ssh://usuario@host:puerto` o un alias de `~/.ssh/config`. Se guardan en `machines.json`, junto a
`settings.json`. Cada máquina tiene un hilo (`krampsta-remote/src/machines.rs`) que corre

```sh
ssh -T -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 [-p puerto] -- destino krampsta-server stdio
```

con las claves, el agente y la configuración de `ssh` de la persona (`BatchMode`: un login que
pediría contraseña falla con su motivo en vez de esperar). Manda `hello` y `list`, y guarda las
listas que el servidor empuja. Su fila dice cómo está: conectando, conectada (y cuántas sesiones
trabajan), inalcanzable (sin ruta, sin `krampsta-server` allí) o rechazada (un login o un
servidor que dicen que no), con el motivo debajo; las dos últimas se reintentan cada 5 s, y la
máquina conserva entretanto las sesiones que listó. Debajo, sus sesiones agrupadas por carpeta,
con su estado. La «×» de la fila, al pasar el ratón, la olvida; sus sesiones siguen allí.

## Una sesión de otra máquina, en una pestaña

Una sesión bajo «Machines» se abre en una pestaña al pulsarla: Krampsta la sigue (`attach`),
recibe su `snapshot` y aplica sus eventos por el mismo camino que los de este ordenador
(`krampsta-ui/src/landing.rs`). Lo que la persona hace en ella va a esa máquina: un mensaje o un
`!comando` (`prompt`, con el proveedor y el modelo elegidos en el composer), escribirle mientras
trabaja (`steer`), pararla (`cancel`), aprobar (`approve`), responder (`reply`), yolo (`set_yolo`)
y sus cambios, que esperan sobre su composer con «Accept» (`write`, allí) y «Reject» (`discard`):
nunca pasan al panel de cambios de este ordenador ni se escriben aquí. Cerrar la pestaña deja de
seguirla (`detach`); su agente sigue allí. Al reconectar, Krampsta la sigue otra vez y su
`snapshot` sustituye lo que había.

Ids: la sesión recibe aquí uno de `REMOTE_IDS` (2⁶²) en adelante, y las ejecuciones de cada
máquina un rango propio (`krampsta-remote/src/follow.rs`), para que nunca coincidan con las de
este ordenador ni con las de otra máquina. No se guarda en el historial de aquí, ni sale en los
workspaces, la búsqueda, `Ctrl+Shift+O` o «Agents». Lo que sólo se puede hacer con una sesión de
aquí (bifurcar, volver atrás, resumir, renombrar) lo dice en vez de hacerlo, y aún no se pueden
mandar imágenes.

## Una sesión nueva en otra máquina

El «+» de una máquina conectada abre un diálogo (`krampsta-ui/src/new_remote.rs`) con una ruta de
allí y las carpetas que hay en ella, que esa máquina lista (`folders`): pulsar una entra en ella, la
flecha sale, y una ruta se puede escribir (Enter va a ella y, si ya está allí, empieza). Se abre en
la carpeta de la última sesión de esa máquina, o en su `~` si no hay o ya no existe. «Start
session» pide la sesión (`open`), que se abre en una pestaña. Las preguntas a una máquina, no a una
sesión, las lleva `krampsta-remote/src/asks.rs`: cada una se contesta una vez, y si la conexión se
corta antes, falla con su motivo. Cerrar el diálogo mientras empieza no la deshace: queda en la
lista de su máquina.

## El proveedor y el modelo de otra máquina

Una sesión de otra máquina elige entre los proveedores de **esa** máquina, no los de este
ordenador: al conectar, Krampsta le pide `providers` y los guarda en su `MachineStatus`. Cada
máquina tiene su elección (`krampsta-ui/src/remote_engine.rs`: un `EngineChoice` por
dirección), compartida por sus sesiones como la de aquí por las de aquí: sus selectores, sobre
el composer, muestran sus proveedores (los que pueden correr allí), y al elegir uno se le piden
sus modelos (`models`), que vuelven con los esfuerzos que toma cada uno. Si su selección no
puede correr allí, pasa a la primera que sí, como aquí; sin modelo no se manda un mensaje (un
`!comando` sí, que no lo necesita). El servidor lista los modelos con su catálogo, una vez por
proveedor aunque varios clientes los pidan a la vez.

## Por hacer

- Recordar entre arranques el proveedor y el modelo elegidos para cada máquina.
- Bifurcar, volver atrás, resumir y renombrar una sesión de otra máquina, y mandarle imágenes.
- Más adelante: iniciar sesión en los proveedores de la otra máquina desde Krampsta, sus archivos,
  su terminal y sus servidores MCP, y otras formas de llegar (Tailscale, WSL, contenedores).
