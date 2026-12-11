# Instrucciones para Astra — auditoría final independiente

Proyecto local: C:\Users\saulo\Documents\ApertureCut-CI
Rama: audit/antigravity-preflight. Revisar HEAD de la rama y registrar su SHA al empezar.
Fork: upstreams/filmcraft, commit 9941996d0b986d171931295109eeb6143b6cdebb, árbol 31b6fa41f1250cf65f440ba32404fa0a56f36d07.
Base anterior: 25c68776032024321992680105d52b7869e1255d.
Repositorio remoto privado SauloTassara/ApertureCut: main aún es anterior; no auditar main como candidato.

Objetivo: una última auditoría de máxima calidad del candidato local antes de autorizar una sola compilación ARM64. Leer AUDIT-CARBON-WEB.md completo y REMEDIATION-CARBON.md; comprobar el código y los diffs reales, no aceptar conclusiones por autoridad del modelo anterior. Priorizar regresiones introducidas por F01–F08 y fallos nuevos P0/P1, no rehacer innecesariamente toda la investigación histórica.

1. Contrastar cada hallazgo F01–F08: ubicación, prueba ejecutada, estado CLOSED / PARTIAL / OPEN / BLOCKED. Investigar pérdida de respuesta al iniciar un job, cancelación explícita/timeout/desconexión, continuación tras estado Unknown y protección de mutaciones por GUI. No equiparar eventos sintéticos con comandos atómicos ni preflight multiarchivo con una transacción.
2. Verificar controles de seguridad: autorización/origen/host, herramientas privadas, acceso Inspect/Project/Full, expansión de secuencias, symlinks, overwrite, ledger/leases/compactación, token rotado, conexión managed cloudflared, estado y cierre del túnel. No usar credenciales reales ni conectar un túnel.
3. Revisar resultado del job local PowerShell 210129e3-e5d7-43cd-9e4e-c09f621f19a7 si todavía está disponible. Ejecutar cargo test --locked --offline y cargo clippy --locked --offline --all-targets -- -D warnings en native. Comprobar cargo check --locked --offline -p filmcraft-automation -p filmcraft-engine -p filmcraft-export -p filmcraft-ui-egui --tests --keep-going y las regresiones de bridge, long_job, exportación protegida, importación explícita y guard real de GUI del workflow. Reutilizar caché; no duplicar una compilación local activa. Indicar cualquier comando bloqueado y motivo exacto.
4. Si hay un defecto verificable, corregirlo localmente con pruebas y commits pequeños. Regenerar patch desde pin 649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0, verificar ida y vuelta por árbol Git, actualizar patches/filmcraft-tree.txt, conservar informe original. Entregar SHA final exacto y worktrees limpios. No tocar el proyecto original C:\Users\saulo\Documents\ApertureCut.
5. Revisar estáticamente macos/ApertureConfig.swift, scripts/build-macos.sh, .github/workflows/build-macos.yml, locks, manifest del companion y firma. Distinguir aprobación previa a compilar de aprobación del producto final. Solo Mac real puede acreditar Swift, ARM64, firma, empaquetado y smoke test.

Entregar docs/AUDIT-ASTRA-FINAL.md: resumen ejecutivo, matriz F01–F08, hallazgos nuevos con severidad/archivo/línea, comandos y resultados reales, SHA exacto y dos veredictos independientes (PREBUILD: PASS/FAIL/BLOCKED; RELEASE: PASS/FAIL/BLOCKED). PREBUILD PASS exige ningún P0/P1 abierto y regresiones locales relevantes aprobadas. RELEASE no puede pasar antes de validar build y ejecución Mac.

Prohibido durante esta auditoría: push, merge, dispatch/rerun de GitHub Actions, publicar, cambiar presupuesto o activar consumo de pago. La compilación queda para la autorización posterior expresa de Saulo. No declarar éxito sin evidencia.
