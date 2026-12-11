# Carbon High — remediación del candidato ApertureCut
Fecha: 2026-12-11. Estado: candidato para auditoría independiente; NO autorizado para compilar/publicar.
Informe de origen íntegro: AUDIT-CARBON-WEB.md (4 P1, 4 P2, 0 P0).
Base ApertureCut: 25c68776032024321992680105d52b7869e1255d.
Base fork: 8895f3221e6ad047728c21ec39803f707945c991.
Fork remediado: 9941996d0b986d171931295109eeb6143b6cdebb.
Upstream FilmCraft: 649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0.
Árbol integrado exacto: 31b6fa41f1250cf65f440ba32404fa0a56f36d07.

## Trazabilidad F01–F08
| ID | Cambio | Evidencia y límites |
|---|---|---|
| F01 P1 | Actualizada prueba de cancelación para exigir resultado terminal negativo y preservación de sidecar ajeno; CI incluye regresiones de exportación, importación y guard de GUI. | Pruebas reales del fork pendientes de resultado; no borrar archivos que puedan pertenecer a terceros. |
| F02 P1 | BridgeClient::execute valida informe terminal positivo; tests de éxito, fallo y ausencia de informe; exportación fuera de batch y espera terminal también en Full. | Validación del núcleo aprobada; validar protocolo real del fork. |
| F03 P1 | Token de cancelación por operación, premiere_cancel, cancelación por timeout y desconexión, worker independiente con ledger y espera acotada, CancelOnDrop sobre job conocido, señal explícita desde relay. | HTTP simulado: timeout señala cancelación y queda Unknown. La señal no equivale a cancelación terminal. Pérdida de respuesta antes de conocer job ID, tareas que superan el período de gracia y transporte real requieren verificación; no afirmar cierre integral. |
| F04 P1 | Snapshot y comparación de epoch/revisión/estado/clipboard en hilo de GUI, comandos de motor y batches en un mismo despacho. Gateway oculta protocolo interno y devuelve stale revision si corresponde. | Regresión de carrera en núcleo aprobada; prueba real ui-egui añadida. Revisar mutaciones por otros caminos y campos de estado. Eventos sintéticos Full son diferidos: no equivalen a comandos atómicos; evitar UI manual concurrente. |
| F05 P2 | Compañero cloudflared incluido con manifest, ruta explícita, PATH restringido, managed provisioning, status local sin credenciales y consulta /readyz. | Contrastado con documentación oficial v0.0.22. Compilación Swift, firma y túnel real Mac pendientes. Comprobar apagado del compañero y exactitud de readiness. |
| F06 P2 | Canonicalización mediante Darwin.realpath; prueba de /tmp contra pwd -P en build. | Prueba del núcleo para symlinks aprobada; ejecutar helper Swift en Mac. |
| F07 P2 | Importación Project pasa indicador interno de archivos explícitos; el motor evita expansión implícita de secuencia. | Regresión real del motor añadida; ejecución pendiente. |
| F08 P2 | Ledger: no olvidar IDs, 128 respuestas en caché, cuerpos hasta 32 KiB, 10.000 reservas por sesión y no por historia, lease estable, compactación segura al iniciar; bloqueo de configuración con editor activo y rotación de token; preflight de outputs derivados antes de sidecar, create_new preservado. | Tests del ledger aprobados. Comprobar reemplazo/compactación y lock en Mac. No es sandbox del SO: carreras de ancestros y exportación parcial ante errores posteriores siguen posibles; no prometer atomicidad multiarchivo. |

## Evidencia ejecutada (no inferida)
- Native: cargo test --locked --offline: 18 unitarias + 7 HTTP = 25/25, 0 fallos; Clippy con -D warnings exit 0. Job PowerShell 6fd452b0-13cd-4087-a847-b62bf4511086.
- Diff --check en fuentes; bash -n scripts/build-macos.sh: OK.
- Patch reconstruido desde el pin con índice temporal: reverse tree exactamente upstream; forward tree exactamente 31b6fa41f1250cf65f440ba32404fa0a56f36d07; commit fork coincide. El script de build verifica el árbol antes de compilar.
- Cargo check y regresiones del fork: job 210129e3-e5d7-43cd-9e4e-c09f621f19a7 sin resultado terminal al redactar este informe; no contar como aprobado. Comprobar resultado y repetir incremental sobre HEAD definitivo si fuera necesario. Job previo agotó tiempo en dependencias.
- Swift/Xcode/ARM64, packaging, codesign y smoke test reales: NO ejecutados sobre este candidato. La ejecución anterior 48801419803 falló antes de generar la app. No extrapolar su typecheck previo.
- Fuentes del túnel verificadas: https://github.com/openai/tunnel-client/tree/v0.0.22 ; docs/deployment/cloudflared.md y docs/health.md.

## Criterio de entrega
Los ocho hallazgos tienen cambios concretos. No se declaran los ocho cerrados: F03/F04 y garantías residuales, más regresiones reales pendientes, requieren veredicto independiente. Cualquier P0/P1 abierto bloquea la autorización. No se lanzó workflow, no se cambió presupuesto ni se subió esta revisión a GitHub.
