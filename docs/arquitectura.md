# Krampsta — arquitectura

La referencia detallada para quien desarrolla Krampsta: qué hay en cada crate y módulo, y cómo
funcionan las partes con más detalle. Las reglas que aplican casi siempre están en `AGENTS.md`;
lee aquí la sección de lo que vayas a tocar.

## Módulos por crate

- `crates/krampsta-core` — dominio puro. **Nunca** depende de Rune, tokio ni proveedores.
  `Session::apply` es la única forma de cambiar una sesión a partir de eventos. `checkpoint`
  (`FileWrite`: lo que Krampsta escribió para una sesión, por el turno que lo propuso;
  `Session::rewind` quita la conversación desde un mensaje del usuario y devuelve un `Restore` por
  archivo, con lo que tenía antes de la primera escritura y lo último que se escribió). `fork`
  (`Session::fork`: una sesión nueva con la conversación hasta antes de un mensaje del usuario, o
  entera; sin tokens, checkpoints ni yolo, y la original no cambia). Una
  respuesta es un `Message` con todo su texto en `content` y sus llamadas en `tool_calls`;
  `tool_text_at` apunta cuánto texto había al empezar cada llamada, y `Message::parts` corta el
  texto por ahí para que el chat dibuje texto, tarjetas, texto… en el orden en que llegaron (un
  mensaje guardado sin ese dato pone las tarjetas primero).
- `crates/krampsta-agent` — `AgentEngine` (contrato), `RunContext`, `AgentHost` (tokio, canal +
  notificador, cambio de motor, listas de modelos, archivos y diff del repo en segundo plano; no
  guarda herramientas: `start`, `write_file`, `list_files`, `diff_repo` y `restore_files` reciben
  las del proyecto que toca, y así corren a la vez ejecuciones en carpetas distintas),
  `EngineCatalog` (qué proveedores y modelos hay, cómo construir un motor), `MockAgent`, `checks`
  (el informe de `run_checks`: `Report::render` para el modelo, `Report::parse` para la tarjeta),
  `MockCatalog`, `Toolbox` (las herramientas como las ve un motor: `specs`, `check`, `run`,
  `files`, `repo_diff`, `restore`…; `AgentHost::restore_files` devuelve los archivos de un rewind
  en orden, en un hilo bloqueante, y responde con un `Restored`), `ToolServers` (cómo ve la UI los servidores MCP: estado por servidor y
  versión; `FixedServers` para escenas y tests), `Machines` (cómo ve la UI las otras máquinas: su
  estado de conexión y sus sesiones, con versión, `add` y `remove`; y seguir una sesión de allí:
  `attach`, `act` con un `RemoteAct`, `drain` de `RemoteUpdate`; `FixedMachines` para escenas y
  tests), `BrowserView` (cómo ve la UI el navegador del
  agente: estado, fotograma, versión, `watch`, `act` e `input`; `FixedBrowser` para escenas y
  tests), `replay` (qué vuelve al modelo de los turnos anteriores: sus herramientas recortadas
  por antigüedad, y el resumen en lugar de lo que cubre;
  `HISTORY_BUDGET`), `compact` (resumir la conversación antes de una ejecución), `hidden` (una
  petición oculta al motor elegido, sin herramientas ni sesión, cuya respuesta va a la app),
  `commit` (el mensaje de commit, con lo que da `Toolbox::commit_context`;
  `AgentHost::propose_commit_message`), `title` (el título de una sesión tras su primer mensaje:
  2–6 palabras en su idioma; `AgentHost::propose_title`, y en la UI `titles.rs`, que no pisa un
  nombre que el usuario puso mientras tanto ni pregunta al `MockAgent`) y `plan`
  (`update_plan`: el plan del modelo para una tarea de varios pasos; no guarda nada, cada llamada
  lleva el plan entero y la tarjeta lo dibuja desde sus argumentos con `Plan::parse`) y `ask`
  (`ask_user`: el modelo pregunta a la persona, con opciones, y espera. No es de un `Toolbox`:
  `RunContext` la ofrece cuando hay herramientas y la ejecuta él, sin `check` ni permiso; emite
  `QuestionAsked` y espera, cancelable, a `AgentHost::reply`; `Reply::Skipped` le dice al modelo
  que siga con su criterio). No depende de Rune.
- `crates/krampsta-providers` — motores reales: `sse` (parser), `http` (cliente `reqwest`, petición
  SSE cancelable, `HttpError`), `access` (URL + cabeceras por petición: clave fija o token de
  cuenta), `OpenAiEngine`, `responses` (motor de la API Responses), `anthropic` (`AnthropicEngine`, la API
  Messages de Claude: `thinking` adaptativo con resumen, `output_config.effort`, `cache_control`,
  `fallbacks` en los modelos que lo admiten; los bloques del asistente vuelven tal cual dentro de la
  ejecución, firma del razonamiento incluida, y el historial se recorta una sola vez, antes de la
  primera petición, para no cambiar lo que precede a esos bloques; en los modelos que atan el
  razonamiento a su conversación, `block_binding.prefix_mismatch_behavior: "drop_block"`, que
  descarta un bloque desfasado en vez de fallar), `steps` (lo común del bucle:
  instrucciones, llamadas a la vez, recorte del historial), `list_models`, `copilot` (device flow,
  token de Copilot), `chatgpt` (código de dispositivo de OpenAI, refresh), `accounts`
  (iniciar/cerrar sesión), `secrets` (llavero del sistema) y `Catalog`. No depende de Rune.
- `crates/krampsta-tools` — las herramientas del agente sobre la carpeta del proyecto
  (`Workspace`, un `Toolbox`): `project` (ninguna ruta sale de la carpeta), `read_file`,
  `list_files`, `update_plan` (de `krampsta_agent::plan`, sin permiso), `fetch` (`fetch_url`: una
  página http/https con el cliente bloqueante de `reqwest`, HTML a texto con `html2text`, topes de
  descarga y de salida, redirecciones sólo dentro del mismo sitio), `search` (crates de ripgrep: `ignore`, `grep-searcher`; reúne hasta `MAX_FOUND`
  coincidencias, las ordena por ruta y da páginas de `MAX_MATCHES`; con más de una, guarda lo encontrado en `Searches`
  (por sesión, las 16 más recientes y 32 MiB como mucho) y las demás páginas se leen con su `cursor`
  sin recorrer otra vez; la huella de cada archivo con coincidencias (`stamp`: la edición propuesta,
  o tamaño y fecha) avisa si cambió; con `KRAMPSTA_SEARCH_PROGRAM` o `Workspace::search_with`, `search/external.rs` lanza en su lugar un programa compatible con ripgrep (rg, bgrep) con `--json`, en la sandbox de los comandos, y convierte su salida en lo mismo; con ediciones propuestas bajo la ruta busca él mismo, y los archivos de secretos se descartan igual), `edit` (`edit_file`, que
  propone, y la escritura al aceptar), `command` (`run_command`; la salida entera, si se omite el medio, va a `outputs`; cada tubería pasa
  por `decode`, que la convierte a UTF-8 si empieza como UTF-16LE: marca de orden o ASCII con un nulo
  tras cada carácter; decide con los dos primeros bytes, o cuatro si el segundo es nulo, para no
  retener una línea corta),
  `background` (`run_command` con `background: true`: el servidor de desarrollo o un watcher, con
  las mismas reglas, sandbox y registro que un comando, sin tiempo límite; responde con su primera
  salida, cuando calla tras imprimir o a los 10 s, y un id del mismo contador que `outputs`;
  `command_output` lee lo que lleva impreso, las últimas 4 MiB con números de línea absolutos, y
  `stop_command` lo para sin pedir permiso; sus tuberías pasan por `decode` como las de un comando;
  sólo la sesión que lo arrancó lo lee o lo para; como
  mucho 4 a la vez; arranca con el `process-wrap` de tokio, `KillOnDrop`, para que en Windows el
  job muera aunque Krampsta caiga, y soltar el `Workspace` los para), `checks`
  (`run_checks`: pasos de comprobación como comandos, con las reglas, el sandbox y la copia de
  `run_command`; pregunta una vez por todos y «siempre» guarda una regla por comando; el informe
  lo escribe y lo lee `krampsta_agent::checks`, con el id en `outputs` de la salida de cada paso que
  corrió, que la tarjeta `components/checks_card.rs` pinta
  paso a paso, escena `checks`; los pasos salen de los dados, del plan que declara
  `.krampsta/checks.json` (`check_plans`: leído del disco, nunca de una edición propuesta, y
  validado; un paso con `windows` usa ese comando en Windows, y se valida en todos los sistemas) o de la detección, y el informe lleva su línea `Plan:`; `Asked` guarda los pasos por los
  que preguntó `check`, que son los que ejecuta la llamada aunque el archivo cambie entre medias),
  `git_status` (resumen de Git de sólo lectura: `git status --porcelain=v2 --branch`
  en la carpeta del proyecto, rutas desde ella, y las propuestas de `Pending`; sin permiso),
  `outputs`
  (`command_output`: la salida guardada en memoria por sesión, que `Call::session` identifica, con
  topes por comando y en total; se lee por líneas o se busca desde `offset`, como mucho `limit`
  coincidencias, y la respuesta dice cuántas quedan y da el `offset` para seguir), `policy` y `permissions` (reglas
  de permisos: comandos y herramientas), `secrets` (qué archivos guardan secretos, por su nombre),
  `snapshot` (copia desechable con las ediciones pendientes para `run_command` con `pending: true`;
  Cargo compila en la caché del usuario, `check-target`; no es un sandbox), `watch`
  (`Toolbox::watch`: vigila la carpeta con `notify` en un hilo propio y llama una vez por ráfaga,
  tras 150 ms quieta o 1 s como mucho; no cuentan `.git`, lo que nombran el `.gitignore` y el
  `.ignore` de la raíz, ni leer un archivo o cambiar sus fechas; soltar el `Watch` la para), `sandbox` (construye
  la orden del shell con `sandbox::start`; escribe sólo en el proyecto, `CARGO_TARGET_DIR`,
  temporales, `/dev` y cachés de herramientas, más `sandbox.writable` de `permissions.json`. En
  Linux, Landlock: el shell se lanza desde un hilo restringido para eso, sin `pre_exec` ni
  `unsafe`, y lo heredan él y sus hijos; `no_new_privs`. En macOS, `sandbox-exec` con un perfil
  Seatbelt que niega toda escritura salvo esas carpetas, por su ruta real. En Windows,
  `krampsta-sandbox-windows` prepara un token *write-restricted* con un SID por carpeta (y les
  da el ACE heredable que deja escribir) y lanza el shell con `CreateProcessAsUserW`; `restricted`
  lo envuelve como un hijo de `process-wrap`, con pipes con nombre asíncronos —`ChildStdout` no
  lee un pipe anónimo— y la carpeta de trabajo sin `\\?\`, que PowerShell 5.1 no acepta. Carpeta
  temporal propia, `%TEMP%\krampsta-sandbox`: sin una en la que escribir, PowerShell se pone en
  modo *ConstrainedLanguage*), `restricted` (Windows), `git` (el diff frente a
  `HEAD` para la vista «Git»: ejecuta `git`, sin consola, con topes), `guidance` (al abrir el
  proyecto lee su `AGENTS.md` de la raíz, con tope `MAX_RULES`; lista sin leerlos los
  `AGENTS.md` de subcarpetas (`find_nested`: los que no oculta `.gitignore`, los menos hondos
  primero, hasta `MAX_NESTED`, sin pasar de `MAX_WALKED` entradas; ~160 ms en `codex`), que el
  modelo lee con `read_file` antes de trabajar en ellas: así las instrucciones no cambian a mitad
  de ejecución ni rompen la caché del proveedor; y lista las skills de
  `.agents/skills/*/SKILL.md` y `.claude/skills/` sólo por nombre, descripción y ruta; el modelo
  abre la guía con `read_file` cuando la necesita, y `read` se la da entera desde la línea 1
  aunque pida un `limit`, sin cortar líneas largas ni pararse en `DEFAULT_LINES`, y lo mismo los `.md`
  de su carpeta (`krampsta_agent::skill_docs::is_skill_doc`); `Workspace` las guarda en un `RwLock` y las
  vuelve a leer al instalar una). `skill_install.rs`: `Toolbox::fetch_skill` descarga una skill de
  una carpeta de GitHub (el árbol por la API, cada archivo de `raw.githubusercontent.com`; rama
  con `/` probada en cada corte; sólo texto, con topes `MAX_FILES`, `MAX_FILE` y `MAX_TOTAL`) sin
  escribir nada, e `install_skill` la escribe con `create_new` en su carpeta nueva (todo o nada).
  No depende de Rune.
- `crates/krampsta-mcp` — cliente MCP sobre el SDK oficial `rmcp`: `McpClient::connect`
  (`Transport::Stdio`, proceso con árbol que se mata entero y sin consola, que sólo hereda las
  variables básicas del sistema, `INHERITED_ENV`, más las suyas, nunca las claves de Krampsta, y
  guarda el final de su stderr para explicar por qué no arrancó; `Transport::Http`, Streamable
  HTTP con cabeceras y token), `tools` y `call` (cancelable, respuesta en texto con tope
  `MAX_REPLY`). `fake` y el binario `krampsta-fake-mcp` son sólo para tests. `config` (`mcp.json`,
  formato `mcpServers` de Claude Desktop), `edits` (un servidor nuevo del formulario, validado, y
  las ediciones de `mcp.json`, que tocan sólo su entrada y conservan el resto), `McpServers`
  (conecta en segundo plano en su propio runtime tokio, aplica al momento lo que cambia Ajustes y
  escribe el archivo en orden, en una tarea propia; cada intento de conexión lleva un número y uno
  viejo se descarta; las herramientas de un servidor listo entran en las ejecuciones siguientes
  como `mcp__<servidor>__<herramienta>`) y `ToolSet` (el `Toolbox` que recibe el agente: el del
  proyecto más los servidores; una herramienta MCP sigue las reglas `tools` y, sin regla,
  pregunta). La app envuelve con `ToolSet` cada proyecto que abre. No depende de Rune; sólo de
  `krampsta-agent`.
  `ToolSet::with_extra` le suma otro `Toolbox` (el navegador): sus herramientas se enrutan a él y
  su propio `check` decide, bajo las reglas `tools` del usuario (`deny` gana; una regla `allow`
  deja de preguntar).
- `crates/krampsta-browser` — el navegador del agente: `launch` (busca Edge o Chrome, o
  `KRAMPSTA_BROWSER`, y lo arranca sin ventana, `--headless=new`, con un perfil temporal y el
  DevTools en un puerto libre del loopback, que lee de `DevToolsActivePort`; árbol de procesos en
  un job object o grupo, que muere con Krampsta; al soltarlo espera a que salga y borra el
  perfil), `cdp` (la conexión websocket con `tokio-tungstenite`: comandos con id y respuesta,
  eventos por `broadcast`), `page` (`Tab`: navegar y esperar a `readyState`, leer con un script que
  numera los elementos con los que actuar en `data-krampsta`, clic con eventos de ratón reales en
  el centro del elemento, escribir con `Input.insertText`, captura PNG; topes `MAX_TEXT` y
  `MAX_ELEMENTS`), `input` (lo que el usuario hace en el panel, `BrowserInput`, como eventos
  `Input.dispatchMouseEvent`/`dispatchKeyEvent` o `insertText`; los atajos llevan su comando de
  edición, `selectAll`…; una tarea los envía en orden desde una cola acotada), `live` (el navegador en marcha, compartido por el agente y la ventana: el
  estado que se ve, actualizado por los eventos de la página, y la retransmisión
  `Page.startScreencast` mientras la ventana mira, un JPEG por cambio decodificado fuera de los
  hilos async; el siguiente llega al confirmar éste) y `Browser` (un `Toolbox` con
  `browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_screenshot` y
  `browser_console` (`console`: el escucha de `live` pasa cada evento de la página a `Console`,
  que guarda los mensajes de `Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, los avisos y
  errores de `Log.entryAdded` salvo los de red, y las peticiones con estado ≥ 400 o
  `Network.loadingFailed` no cancelado, numerados, las 500 más nuevas y 2 KB cada una; la lectura
  va desde `after`, 16 KB como mucho, y nunca arranca el navegador; `Tab::enable_log` activa esos
  dominios después de empezar a escuchar); runtime
  tokio propio; el navegador arranca en el primer uso, se rearranca si se cerró, y cada `Op` corre
  con el `Tab` bloqueado, de una en una; también implementa `BrowserView`, y lo que pide el panel
  no pregunta permiso).
  `tests/real.rs` lo prueba con el navegador de la máquina (`--ignored`). No depende de Rune.
- `crates/krampsta-terminal` — el terminal del usuario: `Shells` (implementa `Terminals`; cada
  shell, PowerShell o `$SHELL`, en un pseudoterminal de `alacritty_terminal::tty`, ConPTY en
  Windows, con el hilo de E/S de su `EventLoop`; el `Listener` guarda título y salida, contesta lo
  que el programa pregunta, `PtyWrite`, y despierta la ventana; la pantalla se construye sólo si
  cambió), `screen` (`snapshot`: las líneas visibles como tramos con el mismo aspecto, los colores
  por defecto y los 16 ANSI para el tema, el resto exactos) y `keys` (cada tecla como los bytes de
  xterm: flechas según el modo de cursor, pegado entre corchetes si el programa lo pidió).
  `tests/real.rs` lo prueba con la shell de la máquina. No depende de Rune.
- `crates/krampsta-remote` — el protocolo entre Krampsta y un `krampsta-server` en otra máquina
  (`docs/remote.md`): `ClientMsg` y `ServerMsg`, una línea JSON por mensaje (`encode`, `decode`,
  `read` con tope `MAX_LINE`, `check_version`). Tipos de cable propios (`wire.rs`: `WireEvent`
  para cada `AgentEvent`, `WireSession` para una sesión entera con su ejecución activa y su
  numeración), con conversión en los dos sentidos, para que `krampsta-core` cambie sin romper el
  protocolo ni dependa de serde. `machines.rs`: el cliente, `RemoteMachines` (el contrato
  `Machines` de `krampsta-agent`): un hilo por máquina que conecta con un `Connector` (`Ssh`:
  `ssh -T -o BatchMode=yes -- destino krampsta-server stdio`), saluda, pide la lista y los
  proveedores, y guarda en su `MachineStatus` lo que llega (también los modelos que se le piden,
  `Machines::models`); reintenta cada `RETRY` y guarda las direcciones en `machines.json`. `Address::parse`
  acepta sólo lo que cabe en un host y un usuario (nunca un `-` delante). `follow.rs`: las sesiones
  seguidas (`attach`, `act`, `drain` del contrato), con ids de aquí (`REMOTE_IDS` en adelante; las
  ejecuciones de cada máquina en un rango propio, `Runs`) y lo que se pregunta por `id`; cada
  conexión las vuelve a seguir al abrirse, y lo que se manda pasa por un hilo escritor con su cola.
  `asks.rs`: lo que se pregunta a la máquina misma (sus carpetas, una sesión nueva), contestado una
  vez por ella o por el corte de la conexión.
  No depende de Rune.
- `crates/krampsta-bench` — el binario `krampsta-bench` (`bench/README.md`), que mide al agente y no
  forma parte de la app: `task.rs` (una tarea de `bench/tasks` y su comprobación: un `check` o,
  con `answer`, los `clave=valor` esperados en la última respuesta), `run.rs` (un
  intento con un `AgentHost` sobre una copia desechable; acepta los cambios, permite sólo los
  comandos, que con `Workspace::require_sandbox` no corren si su sandbox falla, deja fuera las
  herramientas de `--without` con `Workspace::without` y para en sus límites), `metrics.rs` (llamadas, errores y lecturas repetidas, sacadas
  de los mensajes de una sesión) y `report.rs` (la tabla con las medianas).
- `crates/krampsta-server` — el binario `krampsta-server` (`docs/remote.md`): `hub.rs` (`Hub`, el
  dueño de las sesiones en un hilo, que recibe `Input` en orden: mensajes, conexiones y avisos del
  `AgentHost`; lo pendiente de cada sesión como los eventos que lo pidieron; yolo; una cola
  acotada por cliente), `endpoint.rs` (127.0.0.1 con token en `endpoint.json`, un hilo lector y
  otro escritor por conexión), `bridge.rs` (`stdio`: conecta, o arranca el servidor sin pasarle
  handles, y copia stdin/stdout) y `log.rs` (`server.log`). `tests/server.rs` lo prueba por TCP
  con el agente simulado y un motor de guion que llama a `run_command` y `edit_file`. No depende
  de Rune.
- `crates/krampsta-store` — historial en disco: `FileStore` (implementa `SessionStore` de
  `krampsta-agent`; un JSON por sesión, escrito por un hilo propio, de forma atómica; las imágenes
  de los mensajes, en `images/<sesión>-<mensaje>.png`, escritas una vez), `load` (lectura
  bloqueante, fuera del hilo de la UI) y `format` (la forma en disco, versionada, separada del
  dominio; versión 2: el rol `summary`; `writes`, opcional, guarda los checkpoints; `text_at`,
  opcional en cada llamada, su sitio en el texto). Un campo opcional nuevo no sube la versión: una
  versión anterior lo ignora al leer. No depende de Rune.
- `crates/krampsta-ui` — `KrampstaApp` (estado, `state.rs`), `app.rs` (spec, vista raíz, poll,
  teclas, escenas), `views/` (pantallas y paneles), `components/` (piezas) y, por capacidad:
  - `picker.rs` (selector de proveedor y modelo), `accounts.rs` (diálogo de inicio de sesión),
    `approvals.rs` (permitir comandos y herramientas; `Asking::copy` marca un comando con
    `pending: true`, leído de los argumentos de la llamada al llegar la petición, para que el
    diálogo diga que corre en la copia y no ofrezca aplicar antes), `questions.rs` (las
    preguntas de `ask_user`: su cola, el campo de la respuesta propia y el diálogo, que cede el
    turno a un permiso pendiente; cerrarlo salta la pregunta; cuenta como «espera» en «Agents» y
    en los avisos; el modo yolo no las contesta).
  - `projects.rs` (abrir una carpeta: diálogo nativo con `tx.open_folder`, se abre con el
    `ProjectOpener` en el host y sólo entonces se añade como workspace; `groups` agrupa las
    sesiones por `Session::project`, los workspaces abiertos primero, y una sesión sin proyecto
    sigue así, sueltas encima de «Workspaces» en la sidebar, con `loose_tools`: las de los servidores MCP, sin carpeta; sólo
    las que ya estaban al construir la app, la vacía del arranque y los ejemplos, pasan al
    proyecto con que arranca), `workspaces.rs` (varias carpetas abiertas a la vez: la de
    la pantalla vive en los campos de siempre, `project`, `tools`, `review`, `repo` y `files`, y
    las demás esperan en `parked` con sus agentes trabajando; lo que llega para una de ellas, una
    propuesta, una escritura o lo que escribe el yolo, se hace con ella puesta en pantalla un
    momento, `in_workspace`, para que el mismo código sirva para todas; `tools_for` da a cada
    ejecución las herramientas de su carpeta; `next_ask` numera las peticiones de archivos y diff
    para que la respuesta de una carpeta nunca caiga en otra).
  - `prefs.rs` (ajustes entre arranques: tema, anchos, proveedor y modelo, proyecto en pantalla
    y los demás abiertos, que vuelven a abrirse en segundo plano, `reopen_workspaces`; grupos
    plegados; `poll` compara sin asignar y guarda medio segundo después de que paren de cambiar).
  - `session_view.rs` (lo que la ventana guarda por sesión: borrador, ritmo del streaming,
    imágenes, cola), `queue.rs` (escribir mientras el agente trabaja: `submit` con la sesión en
    marcha encola en `SessionView::queued`; la flecha o `Ctrl+Enter` lo pasan a `SessionView::steering`
    con `AgentHost::steer`, el motor lo recoge con `RunContext::take_steering` tras cada ronda de
    herramientas (que emite `AgentEvent::Steered`: un mensaje del usuario con su `run`) y lo no leído
    vuelve a la cola al terminar; `pump` reúne las ejecuciones que terminan y
    `release_queue` manda la cola con `start_run(.., Source::Queue)`, sin imagen ni tocar el
    borrador, o la devuelve al composer si falló o se paró; Escape dos veces, `composer_key` desde
    `on_input_key` del campo, con `Tx::clock` y `STOP_WINDOW`; `poll` quita el aviso al pasar la
    ventana, `expire_stop`), `recall.rs` (↑/↓ traen los prompts anteriores de la sesión al
    composer vacío, también desde `composer_key`; `SessionView::recall` dice cuántos atrás, y sólo
    cuenta mientras el borrador sigue siendo ese prompt: editado, las flechas mueven el cursor),
    `pace.rs` (el ritmo del streaming), `images.rs` (imágenes pegadas y de los
    mensajes, hasta `MAX_ATTACHMENTS` por mensaje en `Message::images`, numeradas al enviarlas
    con `replay::numbered`; en disco, un archivo cada una: se decodifican en un hilo propio y llegan por `pump` a `SessionView`; nunca en
    `view`; sólo se envían si `Provider::images`).
  - `tabs.rs` (sesiones en pestañas, `TabStrip` de rune-kit; la activa es la seleccionada; la
    última no se cierra; Ctrl+W), `reopen.rs` (lo cerrado, pestañas y carpetas, en `closed`; Ctrl+Shift+T lo reabre, saltando lo que ya no puede), `fit.rs` (los paneles laterales se cierran al estrechar la ventana y vuelven al haber sitio, `fit_width`; una barra lateral cerrada cuenta como su barra de iconos, `views/rail.rs`, que `app.rs` pone a la izquierda del `SplitView` mientras está cerrada; el ancho y el arrastre del borde son del `PaneState` de rune-kit), `panes.rs` (dos sesiones lado a lado: `split` guarda la del otro
    panel; la seleccionada es siempre la del panel activo; claves del panel derecho por ruta,
    `krampsta-pane-1/…`).
  - `history.rs` (la pestaña «History» de la vista «Git»: `GitAsk::History` lee el log, que llega
    con las respuestas de Git, `land_commits`; el grafo, `graph.rs` (`layout`: un carril por línea,
    cada fila une los carriles que esperaban al commit y abre los de sus padres), y las fechas en
    palabras se calculan una vez al llegar; `GitAsk::Show` lee lo que cambió un commit; en las
    herramientas, `krampsta-tools/src/history.rs`: `git log --all --topo-order --decorate=full` y
    `git diff` contra el primer padre; la vista, `views/history.rs`, pinta cada fila del grafo con
    `canvas_with`).
  - `git_actions.rs` (las acciones del historial: `GitStep`; Fetch va directo y el resto pasa por
    `Confirm::Git` y `git_dialog`; una a la vez, por `GitAsk::Act`, y al volver,
    `land_git_action` deja su línea y relee todo lo de Git; en las herramientas,
    `krampsta-tools/src/actions.rs`: `pull --ff-only`, `push` con `--set-upstream` si falta,
    `checkout --detach`, y `cherry-pick`/`revert` con `--abort` si chocan; `git` corre con
    `GIT_TERMINAL_PROMPT=0`, así que un remoto que pide contraseña falla en vez de esperar).
  - `changes.rs` (revisar los cambios propuestos: aceptar o rechazar archivos y bloques),
    `files.rs` (la vista «Files»: la lista sale de `Toolbox::files` por `AgentHost::list_files`,
    numerada, y llega por `pump`; caduca al cambiar de proyecto o escribir un cambio,
    `disk_changed`), `disk_watch.rs` (lo demás que llama a `disk_changed`: el `Toolbox::watch` de
    la carpeta en pantalla marca una bandera y despierta la ventana, y `pump` la recoge; volver a
    la ventana tras estar detrás, no el primer foco al abrirse, que dejaría las escenas sin su
    estado; y el final de un `run_command` o `run_checks` en esa carpeta. El mapa y el grafo
    siguen a la vista mientras releen), `git.rs` (la vista «Git»: el diff de `Toolbox::repo_diff` por
    `AgentHost::diff_repo`; caduca con la lista de archivos), `branches.rs` (sobre ese diff: la rama, un
    selector para cambiarla y «Worktree», o, si sólo fallan las ramas, el motivo y «Retry», que llama a
    `refresh_branches`, sin ocultar el diff; que crea un worktree con una rama nueva junto al
    repositorio y lo abre como workspace con una sesión nueva. «Remove worktree…», en el menú de un workspace
    dentro de una carpeta `*.worktrees` (`is_worktree_folder`), pide confirmación
    (`Confirm::RemoveWorktree`) y llama a `Toolbox::remove_worktree`, que comprueba que es un
    worktree, lo quita desde el repositorio principal sin `--force` y borra la rama con `branch -d`;
    al volver, `worktree_removed` cierra el workspace y olvida su `Look`. Git corre en las herramientas
    (`Toolbox::branches`, `switch_branch`, `add_worktree`, en `krampsta-tools/src/branches.rs`)
    por `AgentHost::git` (`host/git.rs`) y vuelve por `pump`; las ramas viven en el `RepoView`
    de cada workspace), `commit.rs` (bajo la barra de ramas: el mensaje, que escribe el agente con
    `AgentHost::propose_commit_message`, y Commit, `GitAsk::Commit`; las dos respuestas llegan con las
    de Git, `land_commit`, y el `CommitForm` vive en el `RepoView`; en las herramientas,
    `krampsta-tools/src/commit.rs`: `git add --all -- .` y `git commit --only -- .`, para no llevarse
    lo preparado fuera del proyecto); el panel con su selector es `views/inspector.rs`.
  - `components/summary.rs` (el resumen de mensajes anteriores en el chat: una línea con su
    cabecera, plegada; se abre como el razonamiento, con `open_reasoning`).
  - `rewind.rs` (volver a antes de un mensaje del usuario: `Confirm::Rewind` en `menus.rs`, el
    diálogo en `components/menus.rs`). `changes.rs` recuerda qué sesión y turno propuso cada ruta
    (`origins`) y, al llegar bien una escritura, la apunta en esa sesión (`keep_checkpoint`, hasta
    `MAX_CHECKPOINT_BYTES`); el rewind rechaza lo que esos turnos propusieron sin aceptar y pide al
    host devolver los archivos (`Toolbox::restore`, que no toca un archivo cambiado desde entonces).
    Los comandos no se registran: lo que cambien no se deshace.
  - `fold.rs` (plegar los mensajes largos del usuario: `fold` calcula el corte en la vista sin
    asignar memoria; lo desplegado va en `SessionView::unfolded`; el botón en `components/message.rs`).
  - `fork.rs` («Fork from here» en el menú de un mensaje del usuario, y `/fork` en `slash.rs`): la
    sesión nueva va primera en la lista, con el mensaje (o lo escrito tras `/fork`) en su composer.
  - `cut.rs` (bifurcar o volver atrás desde un paso de la línea de tiempo o de la repetición:
    como los checkpoints van por turno, `cuts` da a cada mensaje su `Cut`: un prompt corta antes
    de sí, `Cut::Before`, y lo demás tras su turno, antes del prompt siguiente, `Cut::After`.
    `fork_at` va a `fork_into` y `rewind_at` a `ask_rewind`; una repetición de esa sesión se
    cierra, `leave_replay_of`, porque mostraría pasos que ya no son suyos).
  - `search.rs` (buscar sesiones por título y mensajes desde la sidebar; las coincidencias se
    calculan al escribir y en momentos concretos, `sessions_changed`, nunca por frame; `groups`
    las filtra), `rename.rs` (renombrar una sesión en su fila, `SidebarRow::renaming`: Enter
    guarda, Escape cancela, y uno a medias se guarda al elegir otra sesión; `Renamed` dice si es una
    sesión o un workspace), `looks.rs` (nombre y color de cada workspace, `Look` por carpeta en
    `KrampstaApp::looks` y en `Prefs::looks`; `workspace_name` y `workspace_tone` dan lo que muestra
    la sidebar; el submenú «Color» guarda si está abierto en `OpenMenu::sub`), `palette.rs` (la
    paleta de comandos, `Ctrl+K`: comandos y sesiones filtrados por palabras al escribir, como
    mucho `MAX_SHOWN` filas; su diálogo es `views/palette.rs`. Con `Scope::Sessions`, `Ctrl+Shift+O`,
    lista sólo sesiones con carpeta, día y mensajes; `open_session` abre antes la carpeta si está
    cerrada y deja la sesión en `session_waiting`, que `land_projects` muestra al abrirse), `menus.rs` (menús contextuales y
    borrar sesiones; el de un workspace abre una sesión en él o lo cierra, `close_workspace`, que
    espera a que nada corra ni quede por revisar allí).
  - `browser.rs` (la vista «Browser», desde `BrowserView`: el estado se copia en `pump` sólo cuando
    cambia su versión, y cada fotograma sustituye la imagen con `Pixels::set_shared`, sin copiarla;
    `pump` le dice al navegador si la vista está en pantalla, y sólo entonces retransmite; la barra
    de dirección sigue a la página cuando ésta cambia, no mientras se escribe; la imagen de la página
    toma el ratón (`on_drag`: pulsar, arrastrar, soltar), la rueda y, enfocada, el teclado, y los
    pasa en píxeles de la página con `BrowserView::input`; `Ctrl+V` pega el portapapeles del
    sistema; la vista en `views/browser.rs`).
  - `terminal.rs` (la vista «Terminal», desde `Terminals`: pestañas, la primera shell se abre la
    primera vez que se muestra la vista; sólo se lee la pantalla de la pestaña visible y sólo
    cuando cambia la versión; la rejilla sigue al tamaño de la vista, `on_layout`, medido con el
    ancho de una `M` monoespaciada; la vista, `views/terminal.rs`, pinta cada fila con `rich` y
    tramos de color, y el cursor como un bloque; arrastrar selecciona, `on_drag`, con la
    selección de alacritty: simple, por palabras con doble clic y por líneas con triple; `Ctrl+C`
    copia con `Tx::copy` si hay selección y, si no, es la interrupción).
  - `servers.rs` (los servidores MCP en Ajustes, desde `ToolServers`: la lista se copia en `pump`
    sólo cuando cambia su versión; un servidor que falla lo avisa en el composer; el formulario
    para añadir y la confirmación de quitar; la vista en `views/mcp.rs`).
  - `yolo.rs` (el modo yolo de una sesión: contesta solo los permisos; el interruptor y el aviso
    están en `components/composer.rs`; ver «Permisos, en detalle»).
  - Diagramas Mermaid: feature `mermaid` de rune-kit; `message.rs` pasa a `MarkdownStyle` el ancho
    real del texto (`KrampstaApp::text_width`, en `md_media.rs`, de `window_width` y los paneles
    abiertos) como `diagram_max_width`, para que uno ancho se reduzca o pase a vertical en vez de
    cortarse.
  - `drop.rs` (archivos soltados en el composer con `El::on_drop_files`, o elegidos con su +,
    `attach.rs` y `Tx::open_files`: cada imagen va al hilo de imágenes, `Job::DraftFile`, que
    convierte un JPEG en PNG; un archivo del proyecto se menciona con `mention_in_draft`, que
    comparte con la vista «Files»; cualquier otro va al mismo hilo, `Job::TextFile`, y
    `attach::read_text` lo vuelve una `pastes::Paste` con su ruta y su texto en un bloque cercado).
  - `plan_pill.rs` (la pastilla del plan arriba de la conversación: el último `update_plan` desde
    el último mensaje del usuario, si el agente trabaja o quedan pasos; se calcula en `pump` y al
    mostrar la sesión, con sello, y vive en `SessionView::plan` con si está desplegada).
  - `slash.rs` (`/` al principio del composer: los comandos de `keymap::Command` con su nombre
    `keymap.json` con guiones, `/compact`, y las skills que da `Toolbox::skills`, leídas al abrir el
    proyecto con `guidance::read_all`; la lista se calcula al editar el borrador y vive en
    `SessionView::slash`; sus teclas van antes que las del composer, en `composer_key`).
  - `skills.rs` (`AddSkill`: el diálogo que añade una skill de GitHub, un `enum Step` de pedir la
    URL, descargar, revisar cada archivo e instalar, con `AgentHost::fetch_skill` e
    `install_skill` y `land_skills` en `pump`) y `views/skills.rs` (la vista «Skills» del panel
    derecho: las skills que leyó el agente de la sesión seleccionada, con las filas de
    `components/skills_menu.rs` y sus propias claves, `RowKeys`; su «+» abre el diálogo, que
    muestra los archivos en texto plano, no como Markdown; con una guía abierta, la dibuja en
    lugar de la lista con el `Markdown` de rune-kit, y la cabecera lleva su ruta y la flecha
    atrás).
  - `guide.rs` (`OpenGuide`: la guía de una skill cargada que muestra la vista «Skills», una por
    sesión en `Loaded::guide`; el texto sale de `Toolbox::read_doc`,
    `krampsta-tools/src/docs.rs`: sólo `.md` del proyecto, no secretos, hasta `MAX_DOC`, por
    `AgentHost::read_doc` con la `Toolbox` del workspace de la sesión, y llega en `pump`;
    `split_front_matter` saca la descripción de la cabecera YAML; enlaces e imágenes desde la
    carpeta de la guía; escena `guide`).
  - `machines.rs` (`MachineList`: las otras máquinas, desde `Machines`, leídas en `pump` sólo si
    su versión se mueve y agrupadas entonces por carpeta; cuáles están plegadas y el diálogo
    `AddMachine`) y `views/machines.rs` (la sección «Machines» de la sidebar, bajo los workspaces,
    ausente sin máquinas; la «×» de cada fila es el `on_close` de `SidebarRow`; `remote_strip`, la
    barra sobre el composer de una sesión de otra máquina). `remote.rs` (`RemoteSessions`: las
    sesiones de otras máquinas abiertas en pestañas, copia de lo que manda su máquina; `open_remote`,
    `send_remote`, `remote_act` y `land_remote`, y sus cambios, que se escriben allí) y `landing.rs`
    (`land_event`: cómo cae un evento de un agente, de aquí o de otra máquina, y `Landing`, lo que
    deja a `pump`). `remote_engine.rs` (`MachineEngines`: el `EngineChoice` de cada máquina, sobre
    sus proveedores, y `At`, de quién son los que muestra un selector: el composer de una sesión
    de otra máquina elige entre los de esa). `new_remote.rs` (`NewRemote`, con su vista: el diálogo
    que busca una carpeta de otra máquina y empieza una sesión en ella). Cada acción sobre una
    sesión (enviar, parar,
    aprobar, responder, yolo, steer) mira `is_remote` y va al `AgentHost` o a su máquina.
  - `center.rs` (`Center`: qué ocupa el centro, la conversación, «Agents» o el mapa) y
    `repo_map.rs` (el árbol de tamaños del mapa del repositorio, rehecho en `land_files` con los
    bytes que trae `ProjectFiles::sizes`, y `squarify`, el reparto en rectángulos casi cuadrados;
    `views/repo_map.rs` lo coloca en el tamaño que tuvo su área el fotograma anterior,
    `rune::memo::layout_size`, como elementos con posición absoluta, hasta `MAX_BLOCKS`; por
    actividad, `map_marks` junta en cada pasada de la vista lo que espera revisión, lo de
    `agent_map` y `RepoMap::git`, las rutas del último diff de Git que `land_repo` le deja, y pide
    ese diff si el mapa lo necesita y no está leído. El mapa va en un `rune_kit::Canvas` con
    `RepoMap::zoom`, contenido del tamaño del panel; se construye para la escala que tiene, con
    tamaños de pantalla divididos por ella, y reparte `MAX_BLOCKS` por niveles. Los rectángulos
    reciben el arrastre con `on_drag` y lo pasan a `ZoomPan::handle_drag`: un `on_press` le
    quitaría el gesto al lienzo; si no se movió, es un clic que elige el archivo, `picked`, o
    encuadra la carpeta con `fit_rect`, que necesita `grows(true)` para pasar de escala 1).
  - `shot_compare.rs` (comparar las dos versiones de una imagen: `Toolbox::file_versions` las lee
    con `git show` y del disco, por `GitAsk::Versions`; el hilo de imágenes las decodifica, las
    encoge y cuenta los píxeles que difieren (`differ`). `views/shot_compare.rs` dibuja el
    diálogo: el deslizador recorta la vieja sobre la nueva; «Differences» pone las dos en un solo
    elemento con un `ElementShader` WGSL que compara cada píxel con el de la otra mitad. Sin GPU
    (`CpuPainter`), Rune las dibuja sin sombrear).
  - `module_graph.rs` (el grafo de módulos, la otra forma del mapa: `Toolbox::module_graph`
    (`krampsta-tools/src/modules.rs`, que lee el texto de las fuentes, sin compilador) por
    `AgentHost::read_modules`; `pick` elige hasta `MAX_NODES` archivos alrededor de lo marcado y
    `source` escribe el flowchart de Mermaid con `classDef` por actividad, el orden de
    `graph_order` y `linkStyle` en el recorrido. `views/module_graph.rs` lo dibuja con
    `rune_kit::mermaid` en un `Canvas`, guardando la disposición por fuente: es cara; sin nada en el
    recorrido, su línea dice por qué, en una repetición o con una sesión; escena `module-graph-no-path`).
  - `map_replay.rs` (repetir una sesión en el mapa: `beats` saca sus pasos de los mensajes, con
    el archivo de cada llamada, los que encontró un `search` (hasta `SEARCH_FILES`, leídos de su
    respuesta; uno más amplio queda en `wide`) y el contexto hasta ella, `replay::estimated_bytes`; `poll` avanza
    con el reloj, `step_replay`, y pide el siguiente despertar; mientras dura, `map_marks` da sus
    marcas en lugar de las de ahora. La barra va en `views/map_replay.rs`).
  - `agent_map.rs` (qué leyeron con `read_file` y cambiaron los agentes de este arranque en el
    workspace en pantalla, por ruta del árbol; se recalcula en `pump` sólo si cambia su sello, y
    `views/files.rs` lo pinta: ojo y `+/−` en archivos, ojo en carpetas).
  - `card_branch.rs` (qué rama tiene cada workspace que sale en una tarjeta: Git por carpeta,
    `GitAsk::Branches` y `land_card_branch`, aparte del diff de la vista Git en pantalla; al
    abrir «Agents», al arrancar un agente y al cambiar de rama se vuelve a leer).
  - `agents.rs` (la vista «Agents»: las sesiones que han ejecutado algo en este arranque,
    `Agents::ran` desde `start_run`, las que piden permiso primero, las que esperan respuesta
    (`unanswered` al acabar un run sin mirarlas) y las que trabajan; `jump_to_waiting` y
    `next_waiting`, atajo `next_waiting` en `keymap.rs`) y `views/agents.rs` (sus tarjetas, en una
    fila con `flex_wrap`: rama o worktree (`checkout`, `agent_branch`), «Your turn», borde en la
    que saltó el atajo; `answer_in`, `send_from_card`; archivos de `Touched`, `latest_change`; con
    la vista abierta el diálogo de permisos no sale: responde cada tarjeta).
  - `context.rs` (el anillo de contexto junto al composer: `replay::estimated_bytes` frente a
    `HISTORY_BUDGET`, calculado en `pump` y al seleccionar una sesión cuando cambian sus mensajes o
    su estado, en `SessionView::context`; pulsarlo abre su menú, `components/context_menu.rs`
    (`Popover`, abierto en `SessionView::context_open`; su cuerpo hace scroll en una ventana baja):
    el contexto, de qué está hecho (`ContextUse::parts`: `replay::estimated_pieces` agrupado por
    `Kind`, con las herramientas por nombre y la lectura de un `SKILL.md` como skill según
    `loaded_skills::names`), la caché de prompts de la última petición y de la sesión, y los tokens; su «Sum up now» llama a `AgentHost::compact`,
    una ejecución que sólo resume, `compact::now_run`, sobre `Session::reserve`, sin mensaje del
    usuario).
  - `loaded_skills.rs` (las skills que leyó el agente: `loaded` busca en los mensajes los
    `read_file` de un `SKILL.md` bajo `.agents/skills` o `.claude/skills`, por su ruta, y dice
    cuánto de cada guía recibe el modelo (`Reach`) con `replay::calls` a la edad que encontrará el
    próximo prompt, `replay::next_ages`; lo que leyó la ejecución en curso va entero, salvo tras un
    resumen a mitad de ejecución. Suma los trozos (`Piece`) de una guía leída por partes. Se calcula en `pump` y al mostrar la sesión, con sello, en
    `SessionView::skills`) y `components/skills_menu.rs` (su chip y su `Popover`, junto al composer y en la tarjeta de «Agents», `card_chip`); `names` titula
    la tarjeta de la llamada en `components/tool_card.rs`.
  - `components/timeline.rs` (la línea de tiempo junto al anillo: `steps` recorre los mensajes en
    `Popover` abierto en `SessionView::timeline_open`, sólo construido abierto; cada paso hace
    `scroll_into_view` de su mensaje o tarjeta, `keys::message` y `keys::tool`; al pasar por
    encima salen sus botones de bifurcar y volver atrás, `cut_action` con `hover_group`, que la
    barra de la repetición reutiliza para el paso que muestra).
  - `comments.rs` (comentarios sobre los cambios en revisión: viven en `Changes::comments`, por
    workspace, anclados a ruta y línea con la cita tomada al escribirlos; `refresh_diff` los pone
    como anotaciones del `DiffView` y quita los que perdieron su línea; `send_comments` los manda
    como un mensaje a la sesión que propuso el primero, o a su cola).
  - `touched.rs` (los archivos que cambió una sesión, sobre su composer: sus `writes` de primera a
    última versión y sus propuestas en la revisión en pantalla, `Changes::proposer`, con el +/− de
    `FileDiff`; se rehace sólo cuando cambia un sello de esas escrituras y propuestas, en `pump` y
    en `refresh_diff`, y vive en `SessionView::touched`).
  - `mentions.rs` (`@` en el composer: `token` toma la palabra que acaba en el cursor si empieza
    por `@`; `update_mention`, en `on_input_change` y al llegar la lista de archivos
    (`refresh_mentions`), guarda en `SessionView::mention` las `SHOWN` mejores rutas de
    `ProjectTree::paths`, nunca en `view`; `mention_key` va antes que el resto de teclas del
    composer; Escape apunta el `@` cerrado en `mention_closed`. La vista la dibuja anclada a
    `keys::composer_field(id)` (todo el composer, para no tapar a medias sus interruptores) sólo si el borrador sigue teniendo ese `@word` en el cursor).
  - `md_media.rs` (lo que enlaza el Markdown de una respuesta: `Markdown::images` pide a la
    `ImageCache` de Rune, creada en `setup` y guardada en `Images::cache`, el archivo del proyecto
    que nombra la imagen, que Rune lee y decodifica en sus hilos; `on_link_tx` abre la web con
    `Tx::open_url` y un archivo del proyecto con `AgentHost::open_path`, en `host/files.rs`.
    `project_file` resuelve la ruta sin tocar el disco y rechaza lo que salga del proyecto). En
    headless las escenas corren antes de `setup`: la escena `reply-image` crea la caché y espera a
    la imagen con `Image::wait`.
  - `costs.rs` (coste por sesión: tokens por modelo, `Session::by_model`, por los precios por
    millón que pone el usuario; sólo proveedores `Cloud`, sin precios de serie).
  - `keymap.rs` (atajos: `Command` con su nombre en `keymap.json`, `Chord`, secuencias `leader x`;
    `Keymap::default` y `from_json`, que lee el archivo y lista lo que no entiende; `main.rs` lo lee
    junto a `settings.json`. `on_key` ejecuta las combinaciones con `run_shortcut`; la líder va en
    `App::on_key_capture` para que la tecla siguiente no llegue al campo enfocado, y
    `views/leader.rs` muestra las teclas posibles mientras espera. La paleta ejecuta los mismos
    `Command`).
  - `stats.rs` (uso de todas las sesiones por día y por proyecto, para Settings › Usage,
    `views/usage.rs`: cada ejecución se fecha al empezar con `Session::date_run` y sus tokens van a
    `Session::by_day`, por día y modelo; el día es el local, con `chrono`, o el que fija una escena).
  - `side_usage.rs` (tokens que no son de ninguna sesión, como los del mensaje de commit: el
    agente los devuelve con `GitDone::Message`, se suman por día, proyecto y modelo en
    `KrampstaApp::side_usage`, se guardan en `Prefs::side_usage` y `stats.rs` los cuenta como los
    de una sesión). `Cost::Unpriced` lleva la parte con precio, que se muestra como «$1.80 + no price».
  - `attention.rs` (también pide una notificación del sistema con `WindowAttention::notify`, que por
    defecto no hace nada: la implementa `krampsta-app/src/notify.rs` con `rune-notify`, en un hilo
    propio porque en Linux la primera llamada espera al bus de sesión; los tests nunca notifican).
  - `attention.rs` también suena (`WindowAttention::chime`, según `Sounds`, que guardan los ajustes):
    lo implementa `krampsta-app/src/chime.rs`, que sintetiza el aviso y lo toca con el
    `AudioClipPlayer` de Rune, abierto la primera vez que suena; los tests nunca suenan.
  - `attention.rs` (con la ventana detrás, una ejecución que acaba o un permiso pedido hace
    parpadear el botón de la barra de tareas y lo cuenta, por `WindowAttention`; `main.rs` le da
    la ventana real con `App::on_window`; el foco llega por `on_window_focus` en la raíz de
    `rune_kit::root`, no en un hijo).
  - `components/tool_card.rs` dibuja una llamada a `update_plan` como su lista de pasos (hecho,
    en curso, pendiente), siempre visible, y una a `ask_user` con `components/question_card.rs`
    (la pregunta, las opciones y la respuesta, leída del resultado con `Reply::answer_in`); `scenes.rs` guarda las escenas nuevas (`summary`,
    `plan`) para que `app.rs` no pase de ~800 líneas.
  - `components/inline_diff.rs` (el cambio de un `edit_file` dentro de su tarjeta: diff compacto
    de sólo lectura; `ChangeProposed` lleva el `call` y `pump` guarda su `FileDiff` en
    `card_diffs`), `components/code_copy.rs` (el botón Copy de cada bloque de código, por
    `Markdown::code_frame`; un bloque que aún llega lleva la franja sin botón, para que nada salte;
    `CodeBlock` lo identifica por mensaje, tramo de texto entre tarjetas y posición en el tramo).
  - `theme.rs` (único sitio de colores, y `ChatWidth`: el ancho de la conversación), `zoom.rs` (el tamaño de la interfaz: `Cx::zoom` en cada vista), `keys.rs` (claves estables), `sample.rs` (ejemplos sólo
    para capturas y tests: `with_sample_sessions`; la app real arranca con una sesión vacía y el
    historial; al llegar éste, `resume.rs` pone en su lugar la que quedó en pantalla, guardada en
    `Prefs::session`, si la vacía sigue sin tocar).
- `crates/krampsta-app` — binario `krampsta`; construye el catálogo, abre el proyecto inicial
  (`krampsta <carpeta>`, el último abierto o la carpeta actual; en headless, el proyecto y las
  sesiones de ejemplo), conecta los servidores MCP y arranca.

## Historial

Se lee una vez, en `setup` (`load_history`), y llega por `poll` (`take_history`). La UI guarda con
`SessionStore` (sólo encola), en momentos discretos (enviar, fin de herramienta, fin de ejecución,
renombrar, borrar), nunca por delta ni por frame. Con almacén, los ids de sesión salen de
`IdGen::from_clock` para no repetir uno guardado. Las ejecuciones headless (`rune::is_headless()`)
no abren almacén. Un cambio en la forma en disco sube `format::VERSION`; los tests usan
`MemoryStore` o `tempfile`, nunca la carpeta real.

## Compactación

Antes de cada ejecución, `AgentHost::start` llama a `compact::before_run`: si lo que mandarían los
motores (`replay::estimated_bytes`, desde el último resumen) pasa de `COMPACT_AT` (¾ de
`HISTORY_BUDGET`), todo lo anterior a los últimos `KEEP_TURNS` turnos va como transcript
(`TRANSCRIPT_MAX`, lo más nuevo si no cabe) a una petición oculta al mismo motor, sin
herramientas ni audiencia: su texto no llega a la UI, sus tokens sí cuentan. La respuesta llega como
`AgentEvent::Compacted`, que `Session::apply` inserta como mensaje `MessageRole::Summary` antes
del primer mensaje que se queda entero; los motores mandan el resumen como instrucciones
(`SUMMARY_HEADER`) y omiten lo que cubre (`replay::start`). El usuario sigue viendo todo; el chat
marca dónde empieza el resumen (`components/summary.rs`, escena `summary`). Si el resumen falla,
la ejecución sigue sin él y se avisa: `AgentEvent::NotSummarized` (que `Session::apply` no
guarda) deja el motivo en el `SessionView` hasta la siguiente ejecución, y la pista bajo el campo
lo dice (escena `not-summarized`). Su `trimmed` distingue los dos casos, porque se resume al 75 %
del presupuesto pero los motores sólo recortan al pasarlo: antes de la ejecución, `trimmed` es
que `replay::estimated_bytes` pasa de `HISTORY_BUDGET`, y sólo entonces la pista dice que el
modelo puede no ver los turnos más viejos y el modelo recibe `NOT_SUMMARIZED_NOTE` justo antes del
prompt, sólo en esa petición; si no, la pista dice que aún no falta nada. A mitad de ejecución
(`during_run`) nunca se recorta (la petición sale entera, o el modelo la rechaza y la ejecución
falla con su error): `trimmed` es `false`. El agente simulado no puede resumir una conversación con `/fail-summary`. Sólo la
cancelación para la ejecución. Un test que quiera ver el recorte de un motor con un historial largo llama al motor
directamente (`RunContext::detached`), no al host.

**Durante la ejecución** (`krampsta-providers/src/context.rs`, sólo el motor Chat Completions, el
de llama.cpp, Ollama y LM Studio): `trim_history` nunca recorta el turno en curso, así que una
ejecución larga con herramientas crece hasta que el servidor la rechaza. Con herramientas, el
motor pregunta en el paso 0 la ventana del modelo a un servidor local (`GET /props`,
`default_generation_settings.n_ctx`; nunca a uno remoto) y, antes de cada petición, estima sus
tokens (`Fill`: los de entrada y salida que contó la anterior más lo añadido desde entonces, a 3
bytes por token). Pasado el 80 % de la ventana, `openai/fit.rs` resume todo menos las
instrucciones, el prompt y el último paso (si es pequeño y no es lo único hecho) con
`compact::during_run`, que emite `Compacted` antes del prompt de la ejecución, y sigue con
instrucciones + prompt (con el resumen detrás, tras `PROGRESS`) + último paso. El orden importa:
con el resumen delante, Qwen4 volvía a empezar la petición tras cada resumen (probado con
llama.cpp a 16 K: 8 archivos, 28 lecturas y 163 s antes; 10 y 39 s después). El texto para el
resumen lleva la petición fijada arriba (`Transcript::pin`, nunca se recorta) y va entre
`<conversation>` y la orden de resumir, que prohíbe inventar resultados: sin eso, un resumen
siguió el formato «Tool call / Result» y se inventó archivos. Si aun así el servidor responde que no cabe
(`HttpError::ContextFull` → `AgentError::ContextFull`: `exceed_context_size_error` de llama.cpp,
`context_length_exceeded` de OpenAI), resume y reintenta una vez; sin nada que resumir, el error
queda. La petición del resumen no lleva herramientas, así que nunca se compacta a sí misma. Los
servidores falsos de los tests contestan 404 a los `GET` (`tests/context.rs` lo prueba).

## Streaming

El texto en streaming no se pinta según llega: `pace.rs` (`Pacer`) estima a qué ritmo llega y lo
suelta a ese ritmo desde `poll`, con una reserva de ~0,25 s que cubre los huecos entre ráfagas
(`tx.wake_after(Duration::ZERO)` mientras queda texto), por palabras enteras, con
`Markdown::reveal` para el fundido y el chat como growth stack con `edge::WORD_FADE` (los bordes
`FEATHER` recortan la fila a su altura animada y el texto salía línea a línea). Una escena que
prepara una respuesta a medias llama a `catch_up` para mostrarla. Para ver cómo sale, una tira de
fotogramas: `krampsta --scene streaming --frames 16 --start 0.05 --out DIR --strip tira.png --crop
280,140,470,200 --every 1 --cols 2`; una captura suelta no enseña animaciones.
`KRAMPSTA_TRACE_PACE=1` registra métricas de ritmo por fotograma en stderr, sin contenido.
La última palabra espera por si llega el resto, pero sólo 0,3 s (`LAST_WORD`) y nunca si la sigue
una llamada (`Message::text_ended`): la tarjeta de detrás espera a ese texto y no saldría.

Una llamada se ve mientras el modelo la escribe: los tres formatos pasan sus argumentos según
llegan por `providers/writing.rs` (`Writing`), que emite `AgentEvent::ToolCallWriting` con el nombre
de la herramienta, de qué trata (la ruta, en cuanto llega entera) y cuántos bytes lleva, como mucho
una vez cada 256. Queda en `Message::writing`, que no se guarda en disco, hasta que
`ToolCallStarted` la trae entera, llega más texto o termina la ejecución; la pinta
`tool_card::writing` (escena `tool-writing`).

La conversación es una lista virtual (`virtual_rows` en `views/chat.rs`): sólo se construyen los
mensajes cerca de la pantalla, cada fila con la clave de su mensaje (`keys::message`), medida al
construirse y estimada (`ROW_ESTIMATE`) hasta entonces. Con 2 002 mensajes, un commit pasó de
33,1 ms a 0,93 ms (`--release`, `tests/virtual_transcript.rs`, test ignorado que lo mide). Lo que
la fila no alcanza va fuera: el menú abierto de un mensaje lo pinta `menus::message_overlay`
(la fila lleva sólo su disparador), y «trabajando» y el error de la ejecución van tras la lista.
Saltar a algo dentro de una fila sin construir se pide como `"fila/marca"` (la línea de tiempo:
`keys::message(id)/keys::tool(id)`), que construye la fila primero.

## Permisos, en detalle

Antes de ejecutar, `Toolbox::check` dice `Allow`, `Ask` o `Deny`. Con `Ask`, el contexto emite
`ApprovalRequested` y espera (cancelable) a que la UI llame a `AgentHost::answer`; «siempre»
guarda la regla con `Toolbox::remember`. Las reglas viven en `permissions.json` (carpeta de
configuración del usuario):

- Sandbox: cada comando corre bajo Landlock (Linux), `sandbox-exec` (macOS) o un token
  restringido (Windows) salvo `"sandbox": {"enabled": false}`; `commands.log` apunta cómo quedó
  (`on`, `partial`, `unavailable on this system`, `off`), y el resultado acaba con
  `command::ending` de `krampsta-agent` («(Command exit code 0; sandboxed.)»): el modelo lo lee
  ahí y la tarjeta lo lee de vuelta con `command::ended`. Los tests no usan las carpetas del
  usuario (`sandbox::Places` vacío): sólo el proyecto temporal y la carpeta temporal propia. El
  sandbox no sustituye a los permisos: un comando sigue preguntando, y el modo yolo sólo deja de
  preguntar.
- Comandos: `deny` gana y mira cada parte de un comando encadenado; una regla `*` de `allow` sólo
  cubre comandos simples. Cada comando deja una línea en `commands.log` (qué, dónde, quién lo
  permitió, cómo acabó). Los comandos no heredan las claves de los proveedores de IA
  (`command::MODEL_KEYS`); una clave nueva que lea Krampsta del entorno se añade ahí.
- Herramientas que no son comandos ni del `Workspace` (las de un servidor MCP): siguen `tools`
  (`allow`/`deny` por nombre o prefijo `*`); las aplica el `Workspace` o, sin carpeta,
  `Permissions` (un `Toolbox` sin herramientas). Para un nombre `mcp__…`, la `ToolSet` toma un
  `NotNeeded` como `Ask`: un toolbox que no conoce la herramienta nunca la deja pasar sin preguntar.
- Páginas web: `fetch_url` pregunta por sitio; «siempre» guarda `fetch_url:<host>` (sólo ese
  sitio) y `deny` gana. Una redirección a otro sitio se para y el modelo tiene que pedir esa URL,
  que pregunta por su cuenta.
- Navegador: `browser_open`, `browser_click` y `browser_type` preguntan (enseñan la URL, el
  elemento y el texto); `browser_read`, `browser_console` y `browser_screenshot`, no. «siempre» guarda la regla con
  el nombre de la herramienta, para cualquier página.
- Secretos: `read_file` de un archivo de secretos (`secrets.rs`, por su nombre) pregunta;
  «siempre» guarda la regla `read_file:<ruta>`, sólo para ese archivo; `search` se los salta.
  `.gitignore` oculta un archivo en listados, no de una lectura.
- Si `permissions.json` no se puede leer, todo pregunta y nada se guarda encima.
- Modo yolo (`Session::yolo`, guardado con la sesión; `yolo.rs` en la UI): la UI contesta sola,
  con `Decision::Yolo` (→ `Approval::Yolo`, «yolo mode» en `commands.log`), cada
  `ApprovalRequested` de una sesión en yolo, y al activarlo contesta lo que su ejecución ya
  esperaba. El agente no sabe nada del modo: un `Deny` nunca pregunta, así que sigue ganando. Los
  cambios que propone una sesión en yolo se escriben solos (`changes.rs`: `stage_proposal_from`
  marca la ruta, `write_auto` la escribe desde `pump` cuando no hay otra escritura en marcha, por
  el mismo `Toolbox::write` que «Accept»); si la escritura falla, se muestra y no se reintenta.

## Motores y proveedores, en detalle

- `run_command` corre como árbol de procesos que se mata entero (Job Object / grupo de procesos,
  con `process-wrap`) al vencer el tiempo, al cancelar o al salir su shell. La salida va a la UI
  por lotes (`Call::output`, cada 50 ms o 16 KB) y al modelo como cabeza + cola acotadas.
- Instrucciones: todo motor las forma con `steps::instructions(&ctx)` (las de Krampsta, la pista
  de herramientas y, con herramientas, `ctx.guidance()`: lo que dice el proyecto abierto, no las
  reglas de Krampsta). Es sólo texto: no concede permisos. Un `Toolbox` que envuelve a otro (p. ej.
  para sumar herramientas MCP) reenvía su `guidance`.
- El usuario elige proveedor y modelo en la app; cambiar de motor afecta a las ejecuciones nuevas,
  no a la que está en marcha. Las listas de modelos se piden con `AgentHost::fetch_models` y
  llegan por `poll`, nunca desde `view`.
- Cuentas (ChatGPT, Copilot): lo que dependa de APIs no públicas va en su propio módulo
  (`chatgpt.rs`, `copilot.rs`). Un refresh token rotado se guarda en el llavero al momento. En el
  llavero sólo secretos pequeños y duraderos (Windows limita cada entrada a 2560 bytes); los
  tokens de corta duración se renuevan en memoria. Las llamadas al llavero desde async van por
  `spawn_blocking`. Los tests usan `MemoryStore` y un servidor falso, nunca el llavero real.
  Los límites del plan (`EngineCatalog::limits`, hoy sólo ChatGPT) salen de `wham/usage`, junto
  a la API de Codex, como los lee su `/status`; la UI los pide al elegir el proveedor, tras cada
  ejecución y cuando tienen más de 10 minutos (`limits.rs`), y cuenta el reinicio desde que
  llegaron, no desde el reloj de la vista.
- Claves de API guardadas desde la app: `EngineCatalog::set_api_key` (llavero), y el proveedor lo
  anuncia con `Provider::api_key` (`KeySource`). La guardada manda sobre la variable de entorno.
  Los proveedores con clave están en `KEYED` (`catalog.rs`: entrada del llavero, variable y aviso),
  hoy OpenAI y Anthropic; en Ajustes cada uno tiene su propio campo (`KeyField::draft`).
- Para ver qué manda de verdad un backend, `KRAMPSTA_TRACE_SSE=1` escribe en stderr el tipo de
  cada evento del motor Responses (y los nombres de campo de los que ignora), nunca su contenido.
  Pide al usuario esa traza antes de cambiar la petición a ciegas.
- Para grabar fixtures, `KRAMPSTA_RECORD_SSE=<carpeta>` guarda cada stream tal cual (un `.sse` por
  petición, todos los motores). Lleva la conversación entera: el usuario lo activa, y la grabación
  se revisa (y se recorta lo personal o cifrado que no haga falta) antes de versionarla en
  `crates/krampsta-providers/tests/fixtures/`.
- La petición a ChatGPT imita a Codex CLI (`github.com/openai/codex`, `core/src/client.rs`): la
  forma de cada modelo sale del catálogo `codex/models` (`use_responses_lite`,
  `default_reasoning_level`, `supports_reasoning_summary_parameter`). Un modelo Lite exige su
  cabecera y `parallel_tool_calls: false` (si no, HTTP 400). Comprobado con trazas: `gpt-6.2-sol`
  es Lite, con esfuerzo `low` por defecto, y no emite elementos de razonamiento con ningún
  esfuerzo (probados `low` a `max`; `ultra` es un modo de Codex que la API rechaza): el backend no
  lo expone para ese modelo. No lo persigas cambiando la petición.

## Motores: el bucle de herramientas

- Un motor manda `ctx.tool_specs()` al proveedor y ejecuta cada llamada con `ctx.run_tool(..)`
  (hilo bloqueante, cancelable, emite la tarjeta); las de un paso van a la vez con
  `steps::run_calls`, y sus tarjetas terminan en el orden en que acaben (los resultados vuelven
  al modelo en orden). El bucle (pedir → herramientas → resultados → pedir) vive en cada motor,
  porque el formato es de cada API. Los turnos anteriores llevan sus llamadas respondidas (de
  `Message::tool_calls`/`tool_results`) en el orden en que pasaron (`replay::turn`, con
  `Message::parts`): el texto escrito antes de cada llamada va con ella, luego su resultado, y
  al final lo último que escribió (un mensaje guardado sin `tool_text_at` manda primero las
  llamadas y luego todo el texto);
  `krampsta_agent::replay` las recorta por antigüedad: los turnos recientes, hasta
  `RECENT_OUTPUT_MAX` por resultado y `RECENT_TURN_MAX` por turno; los anteriores, una línea y
  sin argumentos largos; los más viejos, sólo el texto. Salvo los documentos de las skills
  (`replay::guides`): la última lectura de cada uno vuelve entera a cualquier edad, de la más
  nueva a la más vieja mientras quepan en `SKILL_DOCS_MAX` (32 KB); las demás envejecen como
  cualquier resultado, y `loaded_skills.rs` lo refleja en su `Reach`. La antigüedad (`replay::ages`) avanza en
  bloques de `TURN_BLOCK` (4) turnos contados desde el último resumen, no de uno en uno: entre
  bloque y bloque los turnos anteriores se mandan idénticos y la caché de prompts del proveedor
  los sigue sirviendo (sólo se acorta una vez el turno recién terminado, que iba entero).
- Caché de prompts: cada petición lleva `steps::cache_key(sesión)` (`krampsta-ses<id>`) como
  `prompt_cache_key` (ChatGPT y la API propia de OpenAI; otros servidores podrían rechazar el
  campo) y como cabecera `session_id` (ChatGPT), para que caiga en la máquina que tiene su
  prefijo; Anthropic usa `cache_control` automático en la raíz. Cada motor lee lo que vino de la
  caché en `Usage::cached` (`input_tokens_details.cached_tokens`, `prompt_tokens_details`,
  `timings.cache_n` de llama.cpp, `cache_read_input_tokens`), y lo que se escribió en ella en
  `Usage::cache_write` (sólo Anthropic: `cache_creation_input_tokens`), que suma por sesión, modelo y día;
  `Session::last_usage` guarda el de la última petición. Una llamada sin resultado (se
  paró la ejecución) no se manda. `trim_history` sigue quitando turnos enteros por presupuesto.
- La última petición de una ejecución (`steps::is_last`, la número `MAX_STEPS`) va con
  `tool_choice: "none"` y la nota `steps::WRAP_UP` al final del último resultado: el modelo
  responde con lo que tiene en vez de acabar en error. Sólo si aun así pide herramientas falla
  con `too_many_steps`.
- Espera con `ctx.sleep(..)` o futuros cancelables; `usage` se emite también si la petición falla
  tras contar los tokens. Devuelve `Ok(())`, `Err(AgentError::..)` o `Err(AgentError::Cancelled)`.
- Una herramienta puede devolver una imagen (`ToolOutput::image` → `ToolResult::image`,
  `ToolImage`: tipo y base64): `read_file` de una imagen sola. Anthropic la mete en el
  `tool_result`; Responses la manda en un mensaje de usuario tras los resultados
  (`IMAGES_NOTE`, que el recorte no cuenta como turno); Chat Completions no la manda y lo dice.
  No se guarda en el historial ni vuelve en `replay`.
- `edit_file` devuelve un `FileChange` (antes/después) y guarda la propuesta como pendiente: las
  lecturas y ediciones siguientes del agente la ven. Aceptar o rechazar un bloque es
  `splice_lines` (lineal) sobre los dos textos; `Toolbox::write` escribe de forma atómica.
- El runtime del `AgentHost` usa `enable_all()`: HTTP necesita el driver de I/O, no sólo el de tiempo.

## Rust idiomático, en detalle

- `Arc`/`Rc` sólo cuando el modelo de propiedad lo exige; `Copy` pequeños, por valor. Si un dato
  se comparte mucho, `Arc<str>` / `Arc<[T]>`.
- Evita asignar de más: `_or_else` en vez de `_or` con valores costosos, `with_capacity` cuando
  se sabe el tamaño, reutiliza buffers en bucles (p. ej. el parser SSE).
- Retrasa el `Box` hasta una frontera de diseño; `dyn` para motores, catálogo y contratos.
- Nada de `block_on` en tokio. Un `expect` en tests explica el invariante.
