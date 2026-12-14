# Batería del agente

Tareas pequeñas con una respuesta conocida, para saber si un cambio en las herramientas o en el
contexto de Krampsta ayuda de verdad al modelo. El porqué y el orden de lo que se quiere medir
están en `docs/mejoras-agentes.md`.

```bash
cargo run -p krampsta-bench -- tasks
cargo run -p krampsta-bench -- run trait-signature --provider chatgpt --model gpt-6.3-astra
cargo run -p krampsta-bench -- report bench/results/results.jsonl
```

**Gasta tokens** de la cuenta o la clave que usa Krampsta. Cada intento para a los 600.000 tokens o
a los 15 minutos (`--max-tokens`, `--max-minutes`). El tope se mira tras cada petición, así que la
última puede pasarlo. Con ChatGPT, cierra antes Krampsta: los dos renuevan la misma sesión y uno
podría cerrar la del otro.

## Rondas por perfil

Desde la raíz, con el perfil Qwen4 ya cargado en llama.cpp y su identificador exacto en `$env:QWEN_MODEL` (PowerShell):

```powershell
cargo run -p krampsta-bench -- run trait-signature,many-manuals --provider llamacpp --model $env:QWEN_MODEL --label normal-512 --times 5 --max-tokens 2000000
```

Son **10 intentos**: cinco rondas de dos tareas en el orden indicado. Los límites son por intento, no por ronda. Se valida toda la lista antes de contactar al proveedor. Cada resultado se guarda inmediatamente; la tabla final resume sólo esta ejecución. Para comparar perfiles, cambia el perfil en el servidor y la etiqueta al repetir, y usa `report` sobre el JSONL. La etiqueta no configura ni verifica el adaptador o microbatch.

La segunda tabla muestra la mediana de entrada + salida y sus extremos, entrada sin caché, llamadas a herramientas y, de ellas, a `run_command`. Cada cifra se calcula por intento antes de tomar la mediana inferior. Los comandos se cuentan por llamadas, no por procesos ejecutados. Estos datos no miden el coste real de inferencia.

## Qué hace un intento

El agente recibe una copia desechable del proyecto, con las herramientas, las instrucciones y el
sandbox de la app. Sus cambios se aceptan en cuanto los propone y sus comandos se permiten; lo demás
que pida permiso (la web, un archivo de secretos) se rechaza y sus preguntas quedan sin respuesta.
Al acabar, la comprobación de la tarea, que el agente no ve, dice si acertó. Las reglas, el
historial y los ajustes de quien lo lanza no se usan ni se tocan.

Cada intento añade una línea a `bench/results/results.jsonl`. `report` agrupa por tarea, etiqueta,
modelo y esfuerzo, y da los aciertos y la mediana de lo demás:

- **Requests**, **Input**, **Cached**, **Output**: peticiones y tokens; `Cached` es la parte de la
  entrada que salió de la caché del proveedor.
- **Largest**: la petición más grande, es decir, cuánto se llenó el contexto.
- **Errors**: llamadas que acabaron en error, incluidos los comandos que salen con otro código que 0.
- **Repeated**: tramos leídos otra vez igual sin que el agente editara el archivo entre medias.
- **Summaries**: veces que se resumió la conversación.

Para comparar un cambio, repite la tarea con el mismo modelo y esfuerzo y otra `--label`. Un intento
suelto dice poco: entre dos iguales ya se midió un 8 % de variación. Los resultados negativos también
se guardan.

## Medir lo que aporta una herramienta

`--without TOOL,...` le quita al agente esas herramientas: no se le ofrecen y una llamada a una falla como si no existiera. Cada resultado guarda cuáles se quitaron (`without`). Para saber si una herramienta nueva ayuda, repite las mismas tareas con y sin ella, en el mismo perfil y seguidas, con dos etiquetas:

```powershell
cargo run -p krampsta-bench -- run repository-overview,repository-statistics --provider llamacpp --model $env:QWEN_MODEL --label normal-512 --times 5
cargo run -p krampsta-bench -- run repository-overview,repository-statistics --provider llamacpp --model $env:QWEN_MODEL --label normal-512-control --times 5 --without search
```

Así se descartaron `repo_summary` y `repo_stats` (`results/repository-control-01.jsonl`): la vista general acertó lo mismo sin ellas (13/20) y gastó menos tokens.

`--search-program PROGRAMA` hace que `search` lance un programa compatible con ripgrep (`rg`, `bgrep`…) en vez de buscar por sí mismo; cada resultado lo guarda (`search_program`). Sirve para comparar motores de búsqueda con las mismas tareas: una tanda sin la opción y otra con ella.

Con bgrep 0.1.7 frente a la búsqueda integrada (`results/search-program-01.jsonl`, Qwen4, 3 rondas de `trait-signature` y `repository-overview`) no hubo diferencia medible: el agente llamó a `search` 5 veces en 12 intentos, sobre proyectos donde una búsqueda tarda milisegundos, y los aciertos variaron como varían entre intentos iguales. bgrep funcionó dentro del sandbox sin errores. Su ventaja (la mitad de tiempo que ripgrep en 891 MB) sólo se notará en repositorios grandes.

## Exploración sin modificar archivos

```powershell
cargo run -p krampsta-bench -- run repository-overview,repository-statistics --provider llamacpp --model $env:QWEN_MODEL --label normal-512 --times 5
```

- `repository-overview`: distingue directorios, archivos, fuentes Rust y miembros declarados de un workspace pequeño.
- `repository-statistics`: distingue bytes, líneas físicas, vacías y no vacías en Markdown, CSV y Python. El valor especial `"bytes":"$bytes"` de la referencia suma los tamaños del proyecto original para admitir tanto LF como CRLF.

Estas tareas usan `answer` en `task.json` en lugar de `check`, sin `solution/` ni `check/`. Sólo se entrega `project/`. Se compara el último mensaje del asistente con las líneas `clave=valor` esperadas, sin importar el orden, los blancos exteriores ni las líneas vacías. Cada campo ausente, repetido o incorrecto puntúa como fallo. La tercera tabla muestra los aciertos por campo; el JSONL guarda los booleanos, no el texto. Una línea adicional, cambios finales en archivos detectados por el banco o una ejecución interrumpida impiden el acierto global. No se penaliza automáticamente el uso de comandos: se mide aparte. No es un control de sólo lectura ni una prueba sobre el repositorio completo.

## Tareas

- `trait-signature`: cambia la firma de un método de un trait y todo lo que depende de ella. Una
  implementación la genera una macro, y hay un archivo que no se puede tocar.
- `many-manuals`: 24 decodificadores, cada uno sacado de su manual, con unas normas que se leen una vez
  al principio. 19 de los manuales se corrigen a sí mismos en su última sección. Mide si el
  agente conserva las normas y no se deja ninguno cuando el trabajo no cabe de una vez. Dos avisos:
  - **El contexto pequeño lo pone el modelo.** Sólo los manuales son 55 KB. Con un servidor local de
    16 K de ventana obliga a compactar a mitad de ejecución; en la ventana de ChatGPT o Anthropic cabe
    entera y lo que mide es el tope de 50 pasos (leer y escribir cada uno por separado ya son 48).
  - Puede pasar de los 600.000 tokens por defecto, que cuentan también los de la caché: para que el
    tope no corte el intento, `--max-tokens 2000000`. El primero gastó 1,1 millones en 42 peticiones.
- `cut-dialog`: un diálogo de Rune que una ventana pequeña corta. El encargo cuenta lo que se ve y la
  comprobación mide lo dibujado a tres tamaños, sin mirar cómo está escrito. Compila Rune antes de
  empezar (unos 2 minutos y 1,7 GB en la carpeta temporal, que no cuentan como tiempo del agente);
  lánzala sin `CARGO_TARGET_DIR`, o el agente compilaría en otra carpeta y desde cero.

Una tarea nueva es una carpeta en `bench/tasks/` con `task.json`, `project/` (lo que recibe el
agente), `check/` (lo que se pone encima para comprobar) y `solution/` (una solución). Un test
verifica que la comprobación falla sin hacer nada y pasa con la solución. Si las dependencias tardan
minutos en compilar, `prepare` en `task.json` es la orden que lo hace antes de que empiece el agente; el
test de esas tareas es lento y va aparte: `cargo test -p krampsta-bench -- --ignored`.
