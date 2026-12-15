# Krampsta — guía para agentes

Krampsta es una app de escritorio nativa (Rust 2024 + Rune/rune-kit) para agentes de programación.
Este archivo recoge las reglas que aplican casi siempre al desarrollarla. **Antes de tocar un crate
o una parte, lee su sección en `docs/arquitectura.md`** (qué hay en cada módulo y cómo funcionan el
historial, el streaming, los permisos y los proveedores). `README.md` describe la app para quien la
usa.

## Crates

- `krampsta-core` — dominio puro (sesiones, mensajes, eventos). `Session::apply` es la única forma
  de cambiar una sesión a partir de eventos.
- `krampsta-agent` — contratos (`AgentEngine`, `Toolbox`, `EngineCatalog`, `SessionStore`,
  `ToolServers`, `BrowserView`, `Terminals`) y `AgentHost` (tokio; canal + notificador hacia la UI).
- `krampsta-providers` — motores reales (OpenAI, Responses/ChatGPT, Copilot, Anthropic) y `Catalog`.
- `krampsta-tools` — las herramientas sobre la carpeta del proyecto (`Workspace`) y los permisos.
- `krampsta-sandbox-windows` — el sandbox de los comandos en Windows (token restringido, ACL y
  `CreateProcessAsUserW`): el único crate con `unsafe`, cada bloque con su `// SAFETY:`.
- `krampsta-mcp` — servidores MCP y `ToolSet` (las herramientas del proyecto más las suyas).
- `krampsta-browser` — el navegador del agente (Edge o Chrome sin ventana, por CDP), un `Toolbox`.
- `krampsta-terminal` — el terminal del usuario: su shell en un PTY real, emulado con
  `alacritty_terminal`; implementa `Terminals`.
- `krampsta-remote` — el protocolo con un `krampsta-server` en otra máquina (JSON por líneas;
  `docs/remote.md`). `krampsta-server` — ese servidor: un binario sin ventana que corre los
  agentes de una máquina para Krampsta en otra.
- `krampsta-bench` — tareas con respuesta conocida para medir al agente sin ventana
  (`bench/README.md`): no forma parte de la app.
- `krampsta-store` — historial en disco. `krampsta-ui` — estado y vistas. `krampsta-app` — el binario.
- Dependencias permitidas: `app → ui → agent → core`, `ui → core`, `app → providers → agent`,
  `providers → core`, `app → tools → agent`, `app → store → agent`, `store → core`,
  `app → mcp → agent`, `app → browser → agent`, `browser → core`, `app → terminal → agent`,
  `app → remote → agent`, `remote → core`, `server → remote`, `server → providers`,
  `server → tools`, `server → store`, `server → agent`, `server → core` (sin Rune),
  `bench → providers`, `bench → tools`, `bench → agent`, `bench → core` (sin Rune),
  `tools → sandbox-windows` (sólo en Windows; no depende de ningún otro crate de Krampsta). Sin
  ciclos. Sólo `ui` y `app` dependen de Rune; la UI nunca depende de `providers`, `tools`, `store`,
  `mcp`, `browser`, `terminal` ni `remote` (los conoce por los contratos de `agent`).

## Comandos (todos deben pasar antes de terminar)

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
bash scripts/snapshots.sh   # lista las capturas que cambiaron: míralas, compilar no basta
```

Los mismos pasos son el plan `full` de `.krampsta/checks.json`, que usa `run_checks`: si cambias
esta lista, cámbialo también (un test los compara). El CI (`.github/workflows/ci.yml`) pasa fmt,
clippy y los tests en Linux, macOS y Windows en cada push; las capturas no (piden GPU): esas,
en local. Código con `cfg` por sistema: el CI es donde se compila de verdad el de los otros dos.

## Rune y la UI

- La API de Rune evoluciona: **no inventes métodos**. Consulta el código en el commit fijado
  (`~/.cargo/git/checkouts/rune-*/44ca45e/`): `crates/rune/README.md`, `crates/rune-kit/README.md`
  y los ejemplos. Antes de hacer un componente propio, busca uno en `rune-kit`.
- Las vistas son funciones puras de `KrampstaApp`: nada de I/O, bloqueos ni trabajo costoso en
  `view`. El trabajo lento va al `AgentHost` (o a un worker) y vuelve por `poll`, que devuelve
  `true` sólo si cambió algo visible. Nada de clones ni asignaciones grandes en `view` ni `poll`.
- Claves de elementos: siempre con prefijo `krampsta-`, en `keys.rs`, usadas en tests y scripts.
- Lo que la ventana guarda por sesión va en `SessionView`, nunca en un campo suelto de `KrampstaApp`.
- Estado con modos = `enum` cuyas variantes llevan sólo sus datos, no grupos de booleanos.
- Layout: un `.scroll(..)` dentro de `.grow()` necesita `.min_h(0.0)` en cada columna intermedia;
  `.grow` tiene base 0.
- Una escena headless (`SCENES` en `app.rs`) por cada estado visual nuevo importante. Las escenas
  **asignan** el estado que muestran (proveedores incluidos: `--snap` arranca con el catálogo real
  de la máquina) y las capturas fijan `KRAMPSTA_PROVIDER=mock`. Tras un cambio visible, la skill
  `verify-ui`.
- Parches: `[patch.crates-io]` del `Cargo.toml` raíz replica los de Rune, todos al mismo SHA.
  Para actualizar, «Actualizar Rune» del README.

### Trampas conocidas

Errores que ya costaron tiempo, con su arreglo. Añade aquí el siguiente, en una línea.

- La conversación es virtual: un mensaje lejos de la pantalla no tiene elementos (ni en
  `rt.elements()`); para llegar a algo dentro, `scroll_into_view("fila/marca")` con la fila
  `keys::message(id)`, y lo que va a `layer` no se pinta desde la fila (`message_overlay`).
- Un `Dialog::fit()` se limita al alto de la ventana, pero su contenido no encoge solo: la lista
  larga va en un `.scroll(..)` con `.shrink().min_h(0.0)` (y su columna padre igual). **Sin
  `.grow`**: en un diálogo `fit`, `.grow` deja la lista en 0 pt.
- Una lista que se recorre con flechas desde otro control (un campo) no sigue a la fila activa
  sola: llama a `tx.scroll_into_view(clave_de_la_fila)` en el manejador de la tecla.
- Rune guarda la posición de un scroll por su ruta de claves: si lo que muestra cambia (otra
  sesión), dale un ancestro con clave propia (`keys::conversation(id)`) o heredará la posición
  de la anterior. Para apuntar a uno concreto, usa la ruta (`"padre/hijo"`).
- Nada encoge por defecto: en una fila, sólo cede lo que lleva `.shrink()`; texto que puede
  cortarse, `.shrink().truncate()`.
- `ElementInfo::visible` es un rect `[x, y, w, h]`, no un `bool`. En los tests, `Runtime` no
  ejecuta `poll` ni `on_key` de `AppSpec` (llama a `s.pump()` tú) y una tecla sólo llega al
  control con foco: haz clic en él antes, aunque la escena marque `focused`.
- Windows bloquea el `.exe` en marcha: con Krampsta abierto, compila o captura con
  `CARGO_TARGET_DIR=target/snapshots`.
- Mensajes `rune: … (debug builds only)` en la salida de tests o capturas: son avisos de layout
  reales (p. ej. un scroll de 0 pt). Arréglalos, no los ignores.
- En headless la ventana recibe el foco al arrancar: nada que relea estado puede colgar del
  primer `window_focus(true)` (sólo de volver tras un `false`), o las escenas pierden el suyo.
- Un `target/snapshots` compartido entre worktrees puede dejar el binario compilado desde otro
  (la escena `reply-image` lee `CARGO_MANIFEST_DIR` y sale con la imagen rota): tras cambiar de
  worktree, `touch crates/krampsta-ui/src/scenes.rs` antes de capturar.

## Agente, herramientas y permisos

- Un motor implementa `AgentEngine::run`: emite con `ctx` (texto, herramientas, `usage` una vez
  por petición), espera de forma cancelable y comprueba `ctx.check_cancelled()`. **No** emite
  `Started` ni eventos terminales (los pone el host) y nunca bloquea un hilo de tokio. Las
  instrucciones salen de `steps::instructions(&ctx)`; el bucle tiene el tope `steps::MAX_STEPS`.
  Tras los resultados de cada ronda de herramientas, añade `ctx.take_steering()` como mensajes del
  usuario antes de la petición siguiente (lo que el usuario escribió mientras tanto).
- Las herramientas nunca escriben: `edit_file` propone y sólo `Toolbox::write`, al aceptar desde
  el panel, toca el disco (comprobando que el archivo sigue como se propuso).
- Permisos: `Toolbox::check` dice `Allow`, `Ask` o `Deny` antes de ejecutar; las reglas viven en
  `permissions.json` y `deny` gana. Los comandos, las herramientas MCP y leer un archivo de
  secretos preguntan sin regla. El texto de la guía o de una herramienta nunca concede permisos.
- Una herramienta nueva va en `krampsta-tools`: lee sólo lo necesario, pone tope a su salida,
  comprueba la cancelación y resuelve rutas con `Project::resolve`. Se prueba con `tempfile`.
- Un proveedor nuevo se añade a `Catalog` (sale solo en los selectores). Peticiones HTTP con
  `http::client()` y `http::stream_sse`; cada motor se prueba contra el servidor falso con un
  stream grabado real.
- Las claves nunca se imprimen ni se versionan (`Debug` a mano en las configs que las llevan;
  llavero del sistema o entorno). Los tests nunca usan el llavero, el historial ni los ajustes
  reales.

## Código

- Rust 2024, `unsafe` prohibido (salvo en `krampsta-sandbox-windows`, que llama a Win32).
  `Result` para lo que pueda fallar; sin `unwrap`/`expect` fuera de tests; errores con
  `thiserror` y mensajes que un usuario pueda leer; nunca tragues un `Err`.
- Presta por defecto; clona sólo si hace falta la propiedad. Despacho estático salvo polimorfismo
  en tiempo de ejecución. Async: ningún `Mutex` vivo a través de un `.await`; trabajo bloqueante
  a `spawn_blocking`; canales acotados salvo razón escrita.
- Tests unitarios al final de cada archivo; de interacción en `crates/krampsta-ui/tests/` con
  `rune::Runtime` (ver `tests/ui.rs`: `click`, `type_text` con `Ime::Commit`, `press`,
  `pump_until_finished`); `tests/scenes.rs` recorre todas las escenas a dos tamaños. Los `tests/*.rs` empiezan con `#![allow(clippy::unwrap_used, clippy::expect_used)]`.
- Lints: no añadas `#[allow]` nuevos; si hace falta, `#[expect(lint, reason = "…")]` local.
- Optimiza sólo con medidas (`criterion`, `dhat`, flamegraph), y pon el número antes/después en el
  commit. Más detalle de Rust idiomático en `docs/arquitectura.md`.
- Archivos de menos de ~800 líneas. Commits pequeños y descriptivos; `Cargo.lock` versionado.

## Hoja de ruta

La lista de tareas, con casillas, es un documento de Claude Docs (no está en el repo):
https://claude.ai/artifact/Dp946THS8hdANaaJg2uxiV

- Al empezar una tarea, léelo con las herramientas de Claude Docs (no con fetch: es privado).
- Al terminarla según sus criterios (validación + `verify-ui` si cambia la UI), marca su casilla.
  No marques lo que no esté hecho y comprobado.
- Una tarea nueva va al hito que corresponda, en una línea y con un verbo, tras releer **todos**
  los hitos por si otra ya la cubre.
- Si la sesión no tiene acceso a Claude Docs, dilo en vez de suponer el estado.

## Skills

- `verify-ui` (`.claude/skills/verify-ui/`): el ciclo de capturas headless y la lista de revisión.
- `rune-api` (skill de usuario): cómo consultar la API real de Rune en el commit fijado.
