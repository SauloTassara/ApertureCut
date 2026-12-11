# Auditoría de ApertureCut · 2026-12-11
Base limpia d09359a, FilmCraft e9dd3c0, Palmier 8805801. Referencias de línea anteriores a las correcciones.

|Nivel|Ubicación|Evidencia y escenario|Remediación / prueba|
|---|---|---|---|
|P0|FilmCraft crates/automation/src/bridge.rs:153|La primera respuesta perdida vuelve al bucle después de write_all. Una edición puede aplicarse dos veces.|Finalizar con resultado incierto tras iniciar el envío. Probar pérdida de respuesta TCP.|
|P1|bridge.rs:85 y long_job.rs:75|Un trabajo ausente produce resultado nulo y éxito.|Devolver error y conservar las salidas. Probar trabajo desaparecido.|
|P1|long_job.rs:100|La cancelación elimina salidas incluso tras fallo de cancelación o agotamiento de la espera.|Conservar archivos si falta confirmación del trabajador.|
|P1|native/src/receipts.rs:25|Los recibos solo residen en un BTreeMap. Reiniciar elimina la evidencia de operaciones.|Pendiente persistencia y reconciliación con el documento.|
|P1|native/src/gateway.rs, comprobación de revisión antes de llamar al backend|La exclusión del gateway solo cubre sus clientes. Una edición manual puede intercalarse.|Pendiente comparación y ejecución en un mismo turno del editor.|
|P2|scripts/build-macos.sh, compilación del editor|Cargo puede actualizar el lock durante el empaquetado.|Fijar resolución antes de considerar reproducible la compilación.|
