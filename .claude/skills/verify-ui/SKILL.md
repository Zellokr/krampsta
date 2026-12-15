---
name: verify-ui
description: Comprobar visualmente la interfaz de Krampsta (crates/krampsta-ui) con capturas headless de Rune y revisarlas antes de dar un cambio por terminado. Úsala después de tocar cualquier vista, componente, tema, layout o escena, cuando el usuario pida ver cómo queda la app, o antes de cerrar una tarea que cambie la UI. Compilar y pasar los tests no prueba que la interfaz esté bien.
---

# Verificar la interfaz de Krampsta

Krampsta se dibuja con Rune, que renderiza headless con el mismo renderer que la ventana y un
reloj virtual: las capturas son deterministas. Este ciclo es el que encontró los fallos
visuales reales del proyecto (título bajo la píldora de estado, Markdown crudo en la sidebar,
diff cortado en el panel estrecho, paneles que aplastaban el chat a 800×560). Síguelo entero.

## 1. Validación de código primero

Todo debe pasar antes de mirar capturas (desde la raíz del repo):

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Si `fmt --check` falla, ejecuta `cargo fmt --all` y repite.

## 2. Renderizar todas las escenas

```bash
bash scripts/snapshots.sh
```

Escribe en `assets/screenshots/`: `krampsta` (estado inicial), `empty`, `changes-empty` (panel de
cambios vacío), `changes` y `change-failed` (cambios propuestos con Accept/Reject por archivo y
por bloque, y una escritura fallida), `command` (comando en marcha con su salida en directo),
`approval` (diálogo para permitir un comando), `approval-mcp` (el mismo para una herramienta de un
servidor MCP), `approval-secret` (leer un `.env`), `running`, `tools`
(tarjetas de herramienta: abierta, un comando sin salida en el sandbox, uno fallido sin sandbox y
otra en curso), `thinking` y `reasoning` (razonamiento
mientras piensa y abierto al terminar), `summary` (mensajes anteriores resumidos, con el resumen
abierto), `yolo` (el interruptor activo y su aviso bajo el composer), `plan` (el plan del agente
como lista de pasos, con su pastilla arriba), `question` (una pregunta del agente: el diálogo con
sus opciones y el campo para responder), `question-answered` (su tarjeta en la conversación, con
la respuesta), `tool-writing` (la tarjeta de una llamada que el modelo aún escribe, con su
tamaño), `plan-pill` (la pastilla del plan desplegada en sus pasos), `interleaved` (una respuesta
que escribe entre sus comandos: cada tarjeta tras el texto anterior), `user-command` (un `!comando`
que lanzó el usuario: su mensaje en monoespaciada y la tarjeta abierta, sin cabecera de Krampsta),
`pasted` (una pregunta en el composer y un log de 240 líneas pegado debajo, plegado en un chip),
`leader` (Ctrl+Space pulsado: la tarjeta con las teclas que pueden seguir, sobre el composer),
`queued` (dos mensajes en cola sobre el composer mientras el agente trabaja), `steer` (un mensaje
que el agente ya leyó entre sus pasos, otro enviado que espera su siguiente paso y uno en cola),
`stop-armed` (el primer Escape: el aviso de que el segundo para el agente), `rewind` (la
confirmación de volver atrás), `reply-image` (una imagen del proyecto y enlaces en una respuesta;
`--at 1.0`), `mermaid` (un diagrama en una respuesta, en su lienzo que se arrastra, con sus botones
− y + y «Open»; `--at 1.0`), `diagram` (el visor de diagramas: uno ancho abierto en grande,
encajado; `--at 1.0`), `completed`,
`failed`, `cancelled`, `settings`, `api-key` y `api-key-saved` (clave de OpenAI escrita y
guardada), `signed-in`, `sign-in` (diálogo con el código), `sign-in-failed` (el fallo, con «Try
again»), `session-menu` (ahora con «Rename»), `rename` (una sesión renombrándose en su fila),
`search` (la sidebar buscando una palabra), `palette` (la paleta de comandos con una letra
escrita), `sessions` (`Ctrl+Shift+O`: sesiones de varios proyectos con carpeta, día y mensajes),
`code-copied` (el botón de un bloque de código tras copiarlo), `message-menu`,
`message-menu-user` (con «Rewind to here…») y `delete-session` (menús contextuales y la
confirmación de borrado), `light`,
`provider-picker`, `effort-picker` (esfuerzo de razonamiento, con ChatGPT), `limits` (los límites del plan de ChatGPT junto a los selectores: 5 h holgada, semana avisando), `model-picker`, `model-error`
(selectores abiertos y servidor local caído), `fresh` (primer arranque: una sesión vacía, sin
ejemplos), `split` (dos sesiones lado a lado), `edit` (el diff de un `edit_file` en su tarjeta),
`image` (un mensaje con captura y otra adjunta al borrador), `projects` (sesiones de tres
proyectos, una plegada), `workspace-look` (`projects` con un workspace renombrado y en rojo, y el
menú de otro abierto en «Color»), `remove-worktree` (`projects` con un worktree abierto como
workspace y la confirmación para quitarlo), `cost` (coste en la barra) y `prices` (precios por
modelo en ajustes), `usage` (1200×1400: el uso por día y por proyecto en ajustes), `mcp-servers`
(un servidor MCP en cada estado, en ajustes), `mcp-add` (1200×1200: el formulario para añadir uno
y la confirmación de quitar otro), `files` (la vista «Files» del panel derecho, con cambios
propuestos marcados), `review-comments` (un comentario guardado bajo una línea del diff y otro
escribiéndose, con la barra de enviar), `slash` (`/s` escrito en el composer, con su lista de
comandos y dos skills), `loaded-skills` (el menú de las skills que leyó el agente, una en cada
estado, y la tarjeta de la última), `agent-skills` (ese menú abierto desde una tarjeta de
«Agents»), `context` (una conversación larga con el anillo de contexto al 61 % junto al
composer), `touched` (una sesión que escribió un archivo y propuso tres, con su lista abierta
sobre el composer), `mention` (`@net` escrito en el composer y la lista de archivos abierta en la
segunda opción), `git` (la vista «Git»: la barra de ramas, cambios sin confirmar y un binario
sólo nombrado), `worktree` (`git` con el campo de la rama de un worktree nuevo abierto y escrito),
`commit` (`git` con un mensaje de commit escrito en su caja), `no-project` y `opening-project`
(fila del proyecto sin carpeta y abriendo otra), `rail` (la barra lateral plegada en su barra de
iconos, con dos workspaces y un agente trabajando), `skills` (la vista «Skills» del panel
derecho: las tres skills que leyó el agente de la sesión, una en cada estado), `skill-url` (el
diálogo para añadir una skill de GitHub, con una URL que falló) y `skill-review` (una skill
descargada abierta en su `SKILL.md`, antes de añadirla; mírala también a 760×520), `guide` (la
guía de una skill cargada en la vista «Skills», en lugar de la lista: la descripción de su
cabecera y el resto como Markdown, con la flecha para volver), `machines` (la sección «Machines»
de la sidebar: una máquina trabajando, otra inalcanzable con su motivo y otra conectando),
`machine-add` (el diálogo para añadir una, con una dirección rechazada), `machine-new-session`
(el diálogo que empieza una sesión en `buildbox`, con las carpetas de allí), `remote-session`
(una sesión de `buildbox` abierta en una pestaña, trabajando, con un cambio propuesto allí sobre
su composer y los selectores con el proveedor y el modelo de `buildbox`), `remote-provider-picker`
(la misma, con el selector de proveedor abierto en los de `buildbox`: Anthropic y Ollama), `narrow`
(800×560) y `jump-latest` (una conversación larga leída muy arriba: el botón redondo que baja a
lo último), `send-message` (script real:
escribe en el composer y pulsa Enter), más `krampsta-tree.json` (árbol de elementos, no versionado).

Para una escena suelta:

```bash
./target/debug/krampsta.exe --snap out/x.png --scene <escena> --size 1200x800 --scale 1
./target/debug/krampsta.exe --list-scenes
./target/debug/krampsta.exe --tree out/tree.json --scene <escena>     # rects, textos, claves
```

Detalles que ya costaron una iteración:

- **El binario usa el catálogo del entorno**, no `KrampstaApp::with_mock`. `snapshots.sh` fija
  `KRAMPSTA_PROVIDER=mock`; si lanzas `--snap` a mano, exporta lo mismo o la captura dependerá
  de las claves de tu máquina.
- **Krampsta abierto bloquea `target/debug/krampsta.exe`** en Windows («Acceso denegado» al compilar).
  No lo cierres sin preguntar: `CARGO_TARGET_DIR=target/snapshots bash scripts/snapshots.sh`
  compila y captura en otra carpeta.
- **Desplegables abiertos**: revisa que el listbox no corte etiquetas (mide 160 pt como
  mínimo) y que el trigger no se salga del panel (en `narrow` sobre todo).

- **Tamaños estrechos llevan `--at 1.0`.** Los paneles se pliegan en `on_layout`, después del
  primer frame; sin `--at` la captura muestra el layout aún sin plegar.
- **El tema es estado de la app, no del sistema.** `--theme light` no cambia nada (Krampsta es
  oscuro por defecto); usa `--scene light`. Las escenas no se combinan: para ver otra escena
  en claro, añade una escena que haga ambas cosas.
- **Los scripts teclean ~30 caracteres por segundo.** Un `key Enter` debe ir después de que
  termine el `type`, o se envía el texto a medias (ver `scripts/send-message.json`).
- **El MockAgent tarda tiempo real**, no virtual: una captura tras enviar mostrará `Running`.
  Para estados finales usa las escenas preparadas (`completed`, `failed`, `cancelled`).
- Rune escribe sus estadísticas por stderr; no es un error.

## 3. Mirar las capturas

Abre con la herramienta de lectura de imágenes las capturas que el script lista como cambiadas
(paso 4) y las de las pantallas que tocaste, y míralas enteras. Si cambias el tema o el layout
general, míralas todas. No des por buena una escena que no has mirado. Repasa en cada una:

1. **Solapes**: título de la barra contra la píldora de estado y el botón de cambios; texto
   contra iconos; paneles contra el contenido.
2. **Texto cortado o mal partido**: palabras sueltas por línea (columna demasiado estrecha),
   títulos sin «…», código que se sale del bloque.
3. **Contenido crudo**: `**`, `` ` ``, `_` visibles fuera del Markdown (previews, títulos).
4. **Fuera de la ventana**: `tests/scenes.rs` ya comprueba que ninguna escena dibuja fuera, a
   1200×800 y a la ventana mínima; a ojo, que nada quede tapado por la sidebar o el panel de cambios.
5. **Estados**: cada uno se distingue (spinner en `running`, punto verde en `completed`, tarjeta
   con borde rojo en `failed`, «Run cancelled.» en `cancelled`) y la fila de la sidebar lo refleja.
6. **Tema**: solo tokens del kit OpenCode (`theme.rs`); nada de colores sueltos. Contraste del
   texto secundario legible en `light` y en oscuro.
7. **Coherencia con Rugents**: Krampsta usa el mismo tema; si una pieza equivalente existe en
   Rugents (tarjetas de herramienta, errores), debe parecerse (`../rugents/docs/screenshots/`).

Si dudas de una medida, abre el árbol (`--tree`) y compara los `rect`/`visible` de las claves
`krampsta-*` en vez de fiarte del ojo.

## 4. Comparar antes y después

Las capturas versionadas son la referencia. Al terminar, `scripts/snapshots.sh` lista las que
cambiaron (`M`) o son nuevas (`??`) respecto a git; con `--check` además falla si hay alguna.
Como el render es determinista, solo deben aparecer las de las pantallas que querías cambiar.
Una captura modificada que no esperabas es una regresión: mírala.

## 5. Cerrar

- Corrige, vuelve al paso 1 y repite hasta que todo esté limpio.
- Si el cambio añade un estado visual nuevo, añade su escena a `SCENES` en
  `crates/krampsta-ui/src/app.rs` y a la lista de `scripts/snapshots.sh`. `tests/scenes.rs` la
  recorre sola.
- Si añade una interacción, cúbrela en `crates/krampsta-ui/tests/ui.rs` (clic por clave
  `krampsta-*`, `Ime::Commit` para teclear, `pump_until_finished` para el agente).
- Al informar, di qué escenas miraste y qué corregiste; si no pudiste renderizar (sin GPU),
  dilo explícitamente.

## Animaciones (streaming)

Una captura es un instante: no enseña si algo sale fluido. Para el texto en streaming, saca una
tira de fotogramas consecutivos de la escena `streaming` (una respuesta recién llegada que el
pacer va soltando con el reloj virtual) y mírala:

```bash
./target/debug/krampsta.exe --scene streaming --size 1200x800 --scale 1 --frames 16 --fps 60 \
  --start 0.05 --out out/frames --strip out/tira.png --crop 280,140,470,200 --every 1 --cols 2
```

Debe avanzar unas palabras en cada fotograma, sin fotogramas repetidos ni líneas que aparezcan
de golpe. Para la ventana real (no headless), `--native --trace run.jsonl --frames 600 --script
…` guarda la marca de tiempo de cada fotograma: los intervalos deben ser los del monitor.
