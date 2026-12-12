# Fiabilidad de Krampsta
Base c92911b · fix/krampsta-reliability · previsión 500 líneas, cortes por tarea, ask-on-risk.
## Specs
S1 «arreglalo» — BUG-01: no finalizar con éxito ni ejecutar herramientas ante EOF prematuro, truncamiento o filtrado. Mantener texto parcial, uso y finalizaciones válidas.
S2 «arreglalo» — BUG-02 y BUG-03: al rebobinar, no recuperar mensajes descartados tras reiniciar ni reutilizar imágenes antiguas al sustituir un turno. Conservar otras sesiones.
S3 «arreglalo» — BUG-04: entregar éxitos y errores de commit y cambio de rama al workspace propietario aunque esté inactivo, sin alterar el visible.
S4 «arreglalo» — BUG-05: conservar is_error de resultados de herramientas en historial Anthropic.
## Tasks
T1 S1 worker · parcial · commit: aabe3df · corte 275 líneas, RED 11 fallos acumulados, GREEN 22/22, fmt OK, high/high_risk aprobado. Verificación independiente sin pruebas por mezcla de T4.
T2 S2 worker · parcial · commits: e54fa49 y 6a08862 · corte 202+30 líneas, RED 3+1, GREEN 22+1, high/high_risk aprobado tras R4-1. Verificación independiente store 2/2; sin registro final de UI aislada.
T3 S3 worker · pendiente · commit: —
T4 S4 worker · verificado · commit: 9e328c0 · corte 45 líneas, RED 2, GREEN 13/13, verificación independiente OK, high/high_risk aprobado.
## Log
L1 arreglalo
L2 Referencia: los cinco fallos de la auditoría anterior. Pruebas de regresión antes de corregir; verificar los comandos de AGENTS.md al cierre.
