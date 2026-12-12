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
