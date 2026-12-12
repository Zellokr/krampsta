# Krampsta: mejoras para agentes de programación

**Estado:** el orden de implementación está acordado y es el hito «Eficacia y autonomía del agente» de la hoja de ruta, donde se marca lo hecho. Lo demás es visión: no compromete su implementación.

**Objetivo:** que un agente pueda entender un proyecto, implementar un cambio y demostrar que funciona antes de pedir al usuario que lo acepte. Medir el éxito por tareas resueltas correctamente, no por el número de herramientas disponibles.

## Principios

- Medir antes y después, y conservar también los resultados negativos.
- No añadir una herramienta sólo porque otros agentes la tengan.
- Más autonomía no es menos seguridad: los cambios se siguen aceptando y los permisos no se amplían.
- Un informe antes que una interfaz nueva.
- No optimizar para un solo proveedor.
- Que compile y pase los tests no basta para dar por buena una mejora pensada para un modelo.

## Orden de implementación

1. **Batería mínima e informe de métricas** (`bench/README.md`). Tres tareas: refactorizar un trait, corregir un diálogo y una tarea larga con poco contexto. El informe sale de los datos que ya guardan las sesiones.
2. **Mover y borrar archivos con revisión.** Se proponen y se aceptan como cualquier otro cambio.
3. **Ejecuciones largas.** Estudiar juntos tres problemas: compactar a mitad de ejecución con ChatGPT y Anthropic, el tope de pasos y la detección de ejecuciones que no avanzan. Compactar evita desbordar la ventana; el presupuesto decide si una tarea compleja puede terminar. Subir `MAX_STEPS` sin más no resuelve ninguno de los dos. Al llegar a un límite, poder continuar desde lo conseguido.
4. **Experimento: el mapa del proyecto como herramienta del agente.** Se queda sólo si la batería mejora.
5. **LSP de sólo lectura sobre los archivos guardados**, empezando por `rust-analyzer`. Por partes y medido con la refactorización del trait.
6. **Entorno persistente para las propuestas pendientes.**
7. **LSP que vea las propuestas pendientes.** Sólo si el 5 demuestra que ayuda.

## Estado comprobado (12 de diciembre de 2026)

- **Compactación:** antes de una ejecución la tienen todos los motores; a mitad de ella, sólo Chat Completions (llama.cpp, Ollama, LM Studio). Responses (ChatGPT) y Anthropic no.
- **Tope de pasos:** `steps::MAX_STEPS` es 50 por ejecución. ChatGPT pide las herramientas de una en una (`parallel_tool_calls: false`, que su modo Lite exige), así que cada llamada gasta un paso. `read_file` lee hasta 32 tramos en una sola llamada, lo que ayuda cuando ya se sabe qué leer, no al explorar.
- **Mapa del proyecto:** `Toolbox::module_graph` ya calcula qué archivo usa a cuál, pero sólo lo ve la interfaz. No conoce símbolos.
- **Archivos:** `edit_file` crea y cambia; no mueve ni borra.
- **Propuestas pendientes:** `run_command` y `run_checks` pueden correr sobre ellas, pero no en segundo plano: un servidor no puede arrancar sobre una propuesta.
- **Métricas:** las sesiones guardan tokens (con los de caché) por modelo y día, y cada llamada con sus argumentos, resultado y si falló. No guardan cuánto duró una ejecución.
- **No existen:** LSP, subagentes, memoria persistente ni DAP.

## Antecedentes experimentales

**CodeGraph por MCP (22 de noviembre de 2026, gpt-6.2-sol): negativo.** Tres tareas de navegación sobre este repositorio, entonces de 106 archivos. Las 12 respuestas fueron correctas con y sin él, pero costó un 26 % más de tokens de entrada (194.007 de media sin él, 243.693 con él) y no ahorró llamadas: el modelo consultaba el grafo y luego buscaba y leía igual. Entre dos intentos sin él la variación fue del 8 %. Por eso el mapa es un experimento y el LSP se mide con una refactorización, no sólo navegando.

**Dónde va el resumen al compactar (Qwen4 con llama.cpp, ventana de 16 K): positivo.** Con los mismos 8 archivos, poner el resumen detrás de la petición en vez de delante bajó las lecturas de 28 a 10 y el tiempo de 163 a 39 s. Compara dos formas de compactar, no compactar con no hacerlo, y sólo se ha probado con ese modelo ([detalle](arquitectura.md#compactación)).

## Visión: cinco capacidades

### 1. Navegación semántica con LSP

Empezar con `rust-analyzer` y un contrato independiente del lenguaje. Ofrecer definiciones, referencias, implementaciones, tipos y diagnósticos. Sincronizar las propuestas pendientes con el servidor de lenguaje sin escribirlas en el proyecto. Añadir después jerarquías de llamadas y renombrados revisables.

**Validación:** cambiar la firma de un método de un trait, localizar las implementaciones y consumidores afectados y comprobar que los diagnósticos reflejan la propuesta. Al descartarla deben volver al estado inicial.

### 2. Contexto recuperable en tareas largas

Krampsta [ya compacta el historial](arquitectura.md#compactación). Ampliar ese mecanismo para conservar objetivo, restricciones, decisiones del usuario, cambios, verificaciones y trabajo pendiente. Permitir recuperar resultados anteriores por referencia y avisar si el archivo consultado ha cambiado. Distinguir estimaciones de contexto de consumos medidos por el proveedor.

**Validación:** forzar una compactación a mitad de una tarea, modificar un archivo previamente leído y comprobar que el agente detecta el cambio, conserva las restricciones y no repite trabajo ya validado.

### 3. Subagentes de solo lectura

Delegar investigaciones independientes con contexto propio, alcance explícito y límites compartidos de coste, tiempo y concurrencia. Cada informe debe incluir evidencias verificables y dudas abiertas. La cancelación de la tarea principal debe detener también a los subagentes.

**Validación:** investigar en paralelo la arquitectura y las pruebas de un cambio. Confirmar que ningún subagente puede escribir ni ampliar permisos y comparar coste, tiempo y precisión con una ejecución individual.

### 4. Entorno persistente para propuestas pendientes

Permitir arrancar un servidor o una aplicación sobre una copia aislada de las propuestas, sincronizar nuevas revisiones y reutilizar la compilación. Identificar qué revisión se ejecutó y marcar como obsoletas las comprobaciones anteriores cuando cambie la propuesta.

**Validación:** proponer un cambio, arrancar la aplicación, inspeccionarla, corregirla y repetir la prueba sin aceptar archivos. Al cerrar el entorno, detener sus procesos y comprobar que el proyecto original conserva los cambios del usuario.

### 5. Verificación visual nativa

Empezar por las escenas de Rune: renderizar una propuesta a distintos tamaños, comparar capturas y recoger avisos de layout. Después, permitir interacciones de teclado, ratón y accesibilidad limitadas a la ventana autorizada, sin capturar el resto del escritorio.

**Validación:** reproducir un diálogo que recorta contenido en una ventana pequeña, corregirlo y verificar visualmente ambos tamaños. Guardar capturas vinculadas a la revisión probada. Distinguir una captura generada de una revisada.

## Visión: fiabilidad y control

| Iniciativa | Resultado esperado |
|---|---|
| Edición transaccional | Proponer creaciones, cambios, movimientos y eliminaciones como un lote. Si una operación falla, no incorporar ninguna. |
| Git y revisión de cambios | Consultar historial y comparar el estado inicial con la propuesta, distinguiendo cambios del usuario y del agente. |
| Memoria persistente | Separar preferencias, decisiones del proyecto y estado de la tarea. Permitir revisar, corregir y borrar recuerdos con fuente y fecha. No guardar secretos. |
| Depuración mediante DAP | Inspeccionar pilas y variables de procesos autorizados, con controles para datos sensibles. |
| Fuentes y documentación | Consultar la versión exacta de una dependencia y descubrir qué documentos privados están disponibles mediante integraciones autorizadas. |
| Revisión independiente | Contrastar el diff con la petición original, detectar regresiones y señalar qué no se pudo comprobar. |
| Autonomía acotada | Definir perfiles de consulta, planificación e implementación con presupuestos y condiciones de parada. Mantener la aceptación explícita de cambios. |
| Herramientas bajo demanda | Descubrir contratos por tarea, agrupar lecturas independientes y devolver errores estructurados con ubicación, efecto y opciones de recuperación. |

## Visión: escala y coste

- **Mapa del proyecto:** derivar módulos, dependencias, puntos de entrada y pruebas de manifiestos y análisis estático. Actualizar solo lo que cambie.
- **Búsqueda híbrida:** combinar texto, símbolos y relaciones de código. Evaluar embeddings solo si mejoran la recuperación frente a esa base.
- **Proveedores y modelos:** aprovechar capacidades nativas como caché, multimodalidad y llamadas paralelas. Comparar modelos por tarea antes de automatizar su selección. Respetar los límites de datos y coste autorizados por el usuario.

## Cómo medir una mejora

1. Fijar repositorio inicial, modelo, configuración, presupuesto y criterios de aceptación. Incluir cambios previos del usuario que deban conservarse.
2. Ejecutar varias veces cada tarea con y sin la mejora, manteniendo constantes las demás condiciones.
3. Registrar aciertos, regresiones, intervenciones del usuario, tiempo, tokens y coste total por tarea correcta. Anotar también verificaciones declaradas sin evidencia.
4. Comparar los resultados y documentar los fallos. No considerar una reducción de tiempo o coste como mejora si se pierde corrección o se vulneran permisos.

Empezar con una tarea y pocas repeticiones, anotar el consumo y calcular el coste antes de ampliar la batería.
