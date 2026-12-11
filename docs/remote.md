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
  App->>Server: {"type":"hello","version":1,"client":"Krampsta 0.1.0"}
  Server-->>App: {"type":"hello","version":1,"server":"0.1.0","machine":"buildbox"}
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
| `attach` | `id`, `session` | `snapshot`, y luego sus `event` |
| `detach` | `session` | — (el agente sigue) |
| `prompt` | `id`, `session`, `text`, `images?`, `selection` {`provider`, `model?`, `effort?`}, `command?` | `started` {`run`} |
| `steer` | `id`, `session`, `text` | `done`, o `error` si no trabaja |
| `cancel` | `session` | su evento `cancelled` |
| `approve` | `session`, `run`, `call`, `decision` (`deny`, `once`, `always`) | el evento siguiente |
| `reply` | `session`, `run`, `call`, `answer?` (sin él: la cerró) | el evento siguiente |
| `write` | `id`, `session`, `path`, `expected?`, `content` | `done`, o `error` sin escribir |
| `set_yolo` | `session`, `on` | — |
| `close` | `id`, `session` | `done` |
| `providers` | `id` | `providers` |

### Del servidor al cliente (`ServerMsg`)

| `type` | Campos |
| --- | --- |
| `hello` | `version`, `server` (su versión), `machine` (su nombre) |
| `sessions` | `id?`, `sessions`: [{`session`, `title`, `folder?`, `status`, `waiting?`, `preview?`}] |
| `opened` | `id`, `session` |
| `snapshot` | `id`, `session` (la sesión entera), `pending` (lo que espera a la persona) |
| `event` | `session`, `event` (uno de `AgentEvent`, por `kind`) |
| `started` | `id`, `run` |
| `done` | `id` |
| `providers` | `id`, `providers`: [{`id`, `label`, `default_model?`, `missing?`, `reasoning_effort`, `images`}] |
| `error` | `id?`, `message` (para leerla la persona; sin `id`, la conexión termina) |

### Reglas

- **Ids**: el cliente pone el `id` de cada petición que espera respuesta, y el servidor lo repite.
  Lo que una sesión hace sola (sus eventos, la lista que cambia) llega sin `id` a todos los
  clientes que la siguen.
- **La foto y los eventos**: `snapshot` lleva la sesión como la tiene el servidor, con la
  ejecución que sigue (`active_run`) y el id de su siguiente mensaje (`next_message`). El cliente
  la reconstruye (`WireSession::into_session`) y aplica los eventos que siguen con
  `Session::apply`, igual que con un motor local: los dos lados numeran los mensajes igual, así
  que un `compacted` que nombra un mensaje cae en el mismo sitio.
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

## Por hacer

- `krampsta-server`: `run` (el dueño de las sesiones, con `AgentHost`, el catálogo, las
  herramientas y el historial de esa máquina) y `stdio` (el puente por SSH).
- La sección «Machines» de la sidebar: máquinas añadidas por `ssh://usuario@host` (o un alias de
  `~/.ssh/config`), su estado de conexión (conectando, conectada, inalcanzable, rechazada; se
  reintenta cada 5 s) y sus sesiones.
- Más adelante: iniciar sesión en los proveedores de la otra máquina desde Krampsta, sus archivos
  y su terminal, y otras formas de llegar (Tailscale, WSL, contenedores).
