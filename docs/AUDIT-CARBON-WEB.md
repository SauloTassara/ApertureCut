# AUDITORÍA INDEPENDIENTE CARBON HIGH — ApertureCut

- **Auditor:** Carbon High (revisión estática independiente por archivos locales, sin ejecución de terminal/CLI ni consulta a otros revisores de esta ronda).
- **Raíz auditada:** `C:\Users\saulo\Documents\ApertureCut-CI`
- **Estado:** Completada (evidencia incremental consolidada en 5 bloques + veredictos explícitos).

---

## Bloque 1 — Verificación de Identidad Git, Baseline y Alcance

### 1.1 Verificación de commits locales (lectura directa de `.git`)
- **Repositorio raíz (`ApertureCut-CI`):**
  - `.git/HEAD` → `ref: refs/heads/audit/antigravity-preflight`
  - `.git/refs/heads/audit/antigravity-preflight` → `25c68776032024321992680105d52b7869e1255d` (**COINCIDE** exactamente con el commit esperado `25c68776032024321992680105d52b7869e1255d`).
- **Fork local (`upstreams/filmcraft`):**
  - `upstreams/filmcraft/.git/HEAD` → `ref: refs/heads/audit/antigravity-integration`
  - `upstreams/filmcraft/.git/refs/heads/audit/antigravity-integration` → `8895f3221e6ad047728c21ec39803f707945c991` (**COINCIDE** exactamente con el commit esperado `8895f3221e6ad047728c21ec39803f707945c991`).
- **Pin upstream (`upstreams.lock.json` y `scripts/build-macos.sh:5`):**
  - `filmcraft`: `649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0` (v0.21.1).
  - `palmier`: `8805801fa4df8bc2dbc57cb0a854a1f5108f95c6` (`last-gpl-source`).
  - `tunnel.lock.json`: `tunnel-client-v0.0.22-darwin-arm64.zip`, SHA-256 `85541db39120f94203903ee81dffc941d26b1d26b3106c4c0721f1e1d44f2d6a` (coincide con `scripts/build-macos.sh:6-7`).

### 1.2 Contraste inicial con `docs/AUDIT-CHECKPOINT.md`
`docs/AUDIT-CHECKPOINT.md` declara explícitamente `Status: DEVELOPMENT CANDIDATE. NOT RELEASE READY` y enumera tanto controles implementados (diario duradero con reservas/terminales, huella v2 ligada a modo de acceso y raíces, creación exclusiva `create_new(true)` en escritores nativos y sidecars, preservación de archivos parciales al cancelar, campo `succeeded` en `Job::to_json()`) como compuertas abiertas de release (`BridgeClient::execute` con `wait: true`, atomicidad en hilo GUI frente a ediciones manuales concurrentes, carreras de reemplazo de ancestros en sistema de archivos, fallo parcial en exportaciones multiarchivo, validación real en macOS ARM64/Keychain/túnel, y suite de regresión real del motor aún no confirmada).

*(Continúa en Bloque 2: Auditoría de `native/`)*

---

## Bloque 2 — Auditoría de Capa Nativa (`native/src/*` y `native/tests/http.rs`)

### 2.1 Cobertura leída en `native/`
- `native/Cargo.toml` (líneas 1–26)
- `native/src/lib.rs` (líneas 1–7)
- `native/src/bin/premiere-relay.rs` (líneas 1–4)
- `native/src/receipts.rs` (líneas 1–198)
- `native/src/gateway.rs` (líneas 1–223)
- `native/src/policy.rs` (líneas 1–233)
- `native/src/relay.rs` (líneas 1–60)
- `native/src/dialogue.rs` (líneas 1–103)
- `native/tests/http.rs` (líneas 1–144)

### 2.2 Verificaciones positivas confirmadas en código
1. **Diario duradero y recuperación de cola truncada (`native/src/receipts.rs:35-96`):**
   - `Ledger::open` bloquea exclusivamente el archivo con `file.try_lock()?` (`receipts.rs:45`), aplica permisos `0o600` y `sync_all()` al directorio padre en Unix (`receipts.rs:39-47`).
   - Sólo considera confirmados los registros terminados en `\n` tras `write_all` + `sync_all` (`receipts.rs:58-66, 87-92`). Una cola parcial sin `\n` se trunca a `committed` (`receipts.rs:68-71`), mientras que un registro completo con `\n` pero JSON corrupto o `operation_id` inválido aborta `Ledger::open` en modo fail-closed sin truncar evidencia (`receipts.rs:60-63`).
   - Registros `Outcome::Pending` tras reapertura pasan a `Outcome::Unknown` con `result = None` (`receipts.rs:73-78`), impidiendo reejecución automática (`gateway.rs:131-137`).
   - Si falla una escritura/fsync en caliente, `self.poisoned = true` bloquea nuevas reservas hasta reinicio y reconciliación (`receipts.rs:84, 88-91`).
2. **Orden de consulta de recibos antes de validación de rutas (`native/src/gateway.rs:130-138`):**
   - La huella `schema: 2` liga `tool`, `arguments` originales (sin mutar aún por `policy.validate`), `expected_revision`, `policy.access` y `policy.roots()`.
   - La búsqueda en `ledger.get(&op)` ocurre **antes** de `self.policy.validate(&name, &mut args)` (`gateway.rs:131` vs `138`), permitiendo devolver el recibo cacheado de una exportación completada aunque el archivo de salida ya exista en disco (cubierto por `native/tests/http.rs:127-144`).
3. **Autenticación HTTP loopback (`native/src/gateway.rs:188-210`):**
   - Comparación en tiempo constante (`subtle::ConstantTimeEq`) de Bearer de 64 hex chars, rechazo de cabecera `Origin` (`403 Forbidden`), validación estricta de `Host == 127.0.0.1:<port>` y límite de cuerpo de 1 MiB (`RequestBodyLimitLayer::new(1_048_576)`).
4. **Política `Access::Project` (`native/src/policy.rs:22-169`):**
   - Rechazo componente a componente de enlaces simbólicos (`symlink_metadata().file_type().is_symlink()`) y reparse points en Windows (`policy.rs:22-39`), rechazo de hardlinks (`nlink() > 1`) en importación Unix (`policy.rs:70-76`).
   - Prohibición de `file.exportMedia` dentro de `command_batch` (`policy.rs:104`), validación estricta de `captionSidecar` como formato escalar (`none`/`""`/`srt`/`vtt`/`scc`/`mcc`, `policy.rs:137-140`), e inyección forzada de `wait: true` y `apertureNoOverwrite: true` (`policy.rs:145-147`).

### 2.3 Hallazgos preliminares detectados en `native/`
- **[H-NAT-01 | P1] Cancelación rota de extremo a extremo en `Relay` y timeout de `Gateway`: trabajo de exportación huérfano en segundo plano sin `jobs.cancel`:**
  - En `native/src/relay.rs:38`, `Relay::call_tool` descarta `_: RequestContext<RoleServer>`, ignorando `ctx.ct` (cancelación MCP por `notifications/cancelled` desde Codex STDIO) y no propaga notificaciones de cancelación ni tokens de progreso al gateway HTTP.
  - En `native/src/gateway.rs:145`, `tokio::time::timeout(Duration::from_secs(600), self.inner.call_tool(req, ctx)).await` **descarta (drop)** el futuro `self.inner.call_tool` al cumplirse 600 s sin activar `ctx.ct.cancel()`. Como `FilmcraftMcp::run_long` (`crates/automation/src/long_job.rs:88-96`) sólo envía `jobs.cancel` cuando `context.ct.cancelled()` despierta el `tokio::select!`, descartar el futuro deja el job de exportación ejecutándose y escribiendo archivos en segundo plano después de que `Gateway` marca `Outcome::Unknown` y libera el mutex `self.ledger`.
  - Agravante en modo `Access::Project`: `PROJECT_COMMANDS` (`native/src/policy.rs:14-20`) incluye `jobs.list` pero **omite `jobs.cancel`**, por lo que el agente tampoco puede cancelar manualmente el job huérfano.
- **[H-NAT-02 | P1] Preflight de revisión en `Gateway` no es atómico con ediciones manuales en GUI (compuerta abierta reconocida):**
  - En `native/src/gateway.rs:141-145`, `self.snapshot(...)` verifica `expected_revision` antes de despachar `self.inner.call_tool`, pero entre `doc_inspect` y la ejecución en el hilo GUI de FilmCraft un operador humano puede modificar la línea de tiempo o cambiar de proyecto/secuencia sin invalidar el despacho en vuelo (reconocido en `gateway.rs:3-4, 38, 139-140` y `docs/AUDIT-CHECKPOINT.md:25`).
- **[H-NAT-03 | P2] Crecimiento ilimitado y bloqueo permanente del diario a las 10.000 operaciones (`native/src/receipts.rs:104` y `aperture_runtime.rs:88`):**
  - `operations.jsonl` es persistente entre sesiones en `~/Library/Application Support/ApertureCut/operations.jsonl` sin rotación ni compactación. Al alcanzar `self.receipts.len() >= 10_000` (`receipts.rs:104`), `reserve()` devuelve permanentemente `Reservation::Full`, inutilizando todas las mutaciones MCP hasta borrar manualmente el archivo.
- **[H-NAT-04 | P2] TOCTOU en validación de ancestros del sistema de archivos (`native/src/policy.rs:22-39, 79-88`):**
  - `real_without_links` valida la ausencia de symlinks en el preflight del gateway antes de enviar la ruta resuelta al motor; un reemplazo concurrente de directorio ancestro por symlink entre `policy.validate` y la apertura real en `filmcraft_export` no está prevenido por `O_NOFOLLOW` / `openat` por descriptor de directorio (reconocido como límite no-sandbox en `docs/AUDIT-CHECKPOINT.md:26`).

*(Continúa en Bloque 3: Auditoría del fork `upstreams/filmcraft`)*

---

## Bloque 3 — Auditoría del Fork `upstreams/filmcraft` y Escritores de Exportación

### 3.1 Cobertura leída en `upstreams/filmcraft` y `patches/`
- `patches/filmcraft-aperture.patch` (completo: líneas 1–1578)
- `upstreams/filmcraft/crates/automation/src/bridge.rs` (líneas 1–716)
- `upstreams/filmcraft/crates/automation/src/long_job.rs` (líneas 1–148)
- `upstreams/filmcraft/crates/automation/src/server.rs` (líneas 1–755)
- `upstreams/filmcraft/crates/ui-egui/src/control.rs` (líneas 580–750)
- `upstreams/filmcraft/crates/engine/src/export_tools.rs` (líneas 1–750)
- `upstreams/filmcraft/crates/engine/src/lib.rs` (líneas 1–140 y hunk `Job::to_json` en parche 1363–1374)
- `upstreams/filmcraft/crates/engine/src/commands.rs` (líneas 1–1300, 3000–3600, 4000–5200)
- `upstreams/filmcraft/crates/engine/src/transcript.rs` (líneas 1–250), `color.rs` (líneas 1–250), `interchange.rs` (líneas 1–160), `presets.rs` (líneas 1–100), `settings.rs` (líneas 1–132), `settings/prefs.rs` (líneas 1–468), `autosave.rs` (líneas 1–365), `proxies.rs` (líneas 1–180)
- Escritores de exportación (`crates/export/src/`):
  - `lib.rs` (líneas 1–196)
  - `output.rs` (líneas 1–245)
  - `format.rs` (líneas 360–631)
  - `run.rs` (líneas 1–294)
  - `job.rs` (líneas 1–931)
  - `mxf_out.rs` (líneas 1–221)
  - `mkv_out.rs` (líneas 1–346)
  - `audio_out.rs` (líneas 1–318)
  - `aac_out.rs` (líneas 1–175)
  - `mp3_out.rs` (líneas 1–62)
  - `pcm.rs` (líneas 1–120)

### 3.2 Verificaciones positivas confirmadas en el fork
1. **No repetición ante respuesta perdida en `BridgeClient::call` (`crates/automation/src/bridge.rs:145-155`):**
   - Se eliminó el reintento automático tras despachar una petición (`Err(_) if attempt == 0 => {}` reemplazado por retorno inmediato de error en línea 154); el reintento de conexión sólo se permite durante `sign_in` antes de escribir el comando (`bridge.rs:119-125`). Cubierto por `lost_reply_does_not_replay_edit` (`bridge.rs:348-362`).
2. **Exportación no destructiva efectiva en todos los escritores nativos (`crates/export/src/*` y `export_tools.rs`):**
   - Todos los formatos pasan por `Out::create` / `Out::create_path` (`MP4`/`MOV` en `job.rs:504`, `MKV` en `mkv_out.rs:221`, `MXF OP1a` y `MXF OP-Atom` audio/vídeo en `mxf_out.rs:151,155`, `WAV`/`AIFF`/`FLAC` en `run.rs:167`, `AAC`/`M4A` en `aac_out.rs:107,111`, `MP3` en `mp3_out.rs:45`) o por `write_output` (`GIF` en `run.rs:276`, secuencias de imágenes en `run.rs:262`), y los sidecars de subtítulos por `write_new_file` (`export_tools.rs:543-545`).
   - Con `settings.no_overwrite == true` (`apertureNoOverwrite`), `validate_output_policy()` rechaza cualquier `OutputSink` externo o `output_file` preabierto (`format.rs:592-597`, invocado en `format.rs:600` y `output.rs:28, 38, 97`), y toda apertura en disco usa `OpenOptions::create_new(true)` (`output.rs:51, 125`).
   - La extensión del sidecar se deriva con `Path::new(&settings.path).with_extension(ext)` validando `ext` alfanumérico (`export_tools.rs:537-542`), corrigiendo el bug de puntos en directorios padre (`v1.2/...`).
   - `export_media` rechaza rutas de carpeta, `export_in_memory()`, `output_file.is_some()` o cambios de directorio padre respecto al solicitado cuando `no_overwrite` está activo (`export_tools.rs:682-692`).
3. **Renderizado de fotograma sin mutar playhead ni selección en modo Bridge (`crates/automation/src/server.rs:483-487` y `crates/ui-egui/src/control.rs:658-671`):**
   - `render_frame` con `seconds` invoca `engine.renderFrame` (`app.session.try_render_program_at(...)`), eliminando la secuencia mutable `playhead.set` → `ui.screenshot` → `playhead.set` → `timeline.select` que podía interferir con la edición interactiva.
4. **Preservación de salidas parciales ante cancelación (`crates/automation/src/long_job.rs:95-110`):**
   - Se eliminó `remove_partial` basado en nombre/mtime; `run_long` solicita `jobs.cancel`, espera hasta `600 * 100 ms = 60 s` la finalización del worker y devuelve error explícito preservando archivos en disco.

### 3.3 Hallazgos detectados en `upstreams/filmcraft`
- **[H-FC-01 | P1] Éxito terminal falso en la ruta `BridgeClient::execute` con `wait: true` y fixtures desactualizados (`crates/automation/src/bridge.rs:88-108, 333, 390-410`):**
  - Mientras `export_tools::export_media` (`export_tools.rs:718-720`) y `long_job::terminal_report` (`long_job.rs:120-128`) exigen `finished == true`, `succeeded == true` y `result.path` no vacío, `BridgeClient::execute` (`bridge.rs:94-107`) sólo comprueba `j["finished"].as_bool() == Some(true)` y la ausencia de `result["error"].as_str()`.
  - Si un job termina con `succeeded: false` sin cadena `"error"` o con `result: null` / `{}` (p. ej. fallo de serialización a `Value::Null` en `crates/engine/src/lib.rs:750` o estado terminal incompleto), `BridgeClient::execute` devuelve `Ok(start)` (éxito falso).
  - Ruta alcanzable: en modo `Access::Full`, `command_batch` (`crates/automation/src/server.rs:381-405`) ejecuta cada paso vía `self.run_on` → `BridgeClient::execute`, permitiendo `{"id":"file.exportMedia","params":{"path":"...","wait":true}}` y haciendo que `Gateway` persista `Outcome::Complete` en `operations.jsonl` sobre un éxito falso. (Confirmado también como pendiente en `docs/AUDIT-CHECKPOINT.md:24`; los tests `bridge.rs:333, 391, 406` aún usan el esquema antiguo sin `"succeeded": true` ni `"path"` en `result`).
- **[H-FC-02 | P2] Expansión implícita de secuencias de imágenes en `file.import` si la preferencia GUI `import_image_sequences` está activa (`crates/engine/src/commands.rs:1182-1198` vs `native/src/policy.rs:113-115`):**
  - `Policy::validate_import` rechaza `image_sequence: true` (`policy.rs:113-115`) porque los fotogramas hermanos no pasan por `Policy::existing_media` (control de symlinks y hardlinks). Sin embargo, en `commands.rs:1183`, `let detect = !as_sequence && s.prefs.media.import_image_sequences && paths.len() == 1;` activa igualmente `import_image_sequence_at_rate` cuando `imageSequence` es `false` u omitido si el usuario activó *Settings ▸ Media ▸ Import image sequences* en la GUI (`false` por defecto en `autosave.rs:339`, pero modificable en la interfaz). En ese caso, fotogramas hermanos numerados (`shot001.png`, etc.) que sean symlinks o hardlinks hacia fuera de `approved_roots` serían abiertos por `image_sequence_frames` sin pasar por `real_without_links`.
- **[H-FC-03 | P2] Escritura parcial no revertida en exportaciones multiarchivo bajo `no_overwrite` (`crates/engine/src/export_tools.rs:574`, `crates/export/src/mxf_out.rs:134-155`, `crates/export/src/run.rs:250-268`):**
  - `write_sidecar` (`export_tools.rs:574`) crea en disco `<stem>.srt`/`.vtt` **antes** de que el hilo de exportación abra el contenedor principal (`Out::create`). Si el contenedor derivado (p. ej. `audio.mov.wav` al exportar `path: "audio.mov", format: "wav"`, o un canal `keep_A2.mxf` / fotograma `shot005.png`) ya existe, `create_new(true)` aborta sin sobrescribir ningún archivo preexistente (la garantía no destructiva se cumple), pero deja en disco los archivos nuevos creados previamente en la misma operación (`audio.mov.srt`, `keep_A1.mxf`, `shot000..004.png`). Documentado como límite conocido en `docs/AUDIT-CHECKPOINT.md:26`.

*(Continúa en Bloque 4: Auditoría de `build-macos.sh`, manifiestos, lockfiles, runtime y Swift)*

---

## Bloque 4 — Auditoría de `build-macos.sh`, Manifiestos, Lockfiles, Runtime, Swift y CI

### 4.1 Cobertura leída en integración y empaquetado macOS
- `scripts/build-macos.sh` (líneas 1–70)
- `.github/workflows/build-macos.yml` (líneas 1–65)
- `macos/ApertureConfig.swift` (líneas 1–193)
- `macos/Info.plist` (líneas 1–18)
- `upstreams.lock.json` (líneas 1–15) y `tunnel.lock.json` (líneas 1–7)
- `native/Cargo.toml` (líneas 1–26) y `native/Cargo.lock` (líneas 1–120)
- `upstreams/filmcraft/Cargo.toml` (líneas 1–120)
- `upstreams/filmcraft/apps/filmcraft/Cargo.toml` (líneas 1–66)
- `upstreams/filmcraft/apps/filmcraft/src/aperture_runtime.rs` (líneas 1–118)
- `upstreams/filmcraft/apps/filmcraft/src/main.rs` (líneas 195–745)
- `upstreams/filmcraft/crates/ui-egui/src/os_window.rs` (líneas 1–111), `lib.rs` (líneas 1–160), `exit_hook.rs` (líneas 1–42)
- `upstreams/filmcraft/crates/automation/src/server/tests.rs` (líneas 1–592)
- `upstreams/filmcraft/crates/engine/src/export_tests.rs` (líneas 1410–1454)
- `README.md` (líneas 1–29)

### 4.2 Verificaciones técnicas de compilación, manifiestos y runtime
1. **Resolución de ruta y lockfiles (`Cargo.toml` / `Cargo.lock`):**
   - `upstreams/filmcraft/apps/filmcraft/Cargo.toml:46` declara `aperture-native = { path = "../../../../native" }` bajo `[target.'cfg(target_os = "macos")'.dependencies]`. Contando desde `<ROOT>/upstreams/filmcraft/apps/filmcraft`, los cuatro niveles `..` apuntan exactamente a `<ROOT>/native`.
   - Ambos workspaces fijan `edition = "2024"` y `rust-version = "1.95"` (`native/Cargo.toml:4-5`, `upstreams/filmcraft/Cargo.toml:8-10`), compatibles con `File::try_lock()` y con el toolchain `1.99.1` instalado en `.github/workflows/build-macos.yml:34`.
   - `patches/filmcraft-aperture.patch:1-509` incluye la actualización de `upstreams/filmcraft/Cargo.lock` con `aperture-native 0.1.0`, `rmcp 3.6.0` (`=3.6.0` en `native/Cargo.toml:11`), `axum 0.8.9`, `reqwest 0.13.5`, `tower-http 0.6.11` y `signal-hook-registry` para `tokio/process`, permitiendo `cargo build --locked` en `scripts/build-macos.sh:35` (el comentario de la línea 34 sobre modificación del lockfile en el primer build quedó obsoleto respecto al `--locked` de la línea 35, pero no rompe la ejecución porque el parche ya actualiza `Cargo.lock`).
2. **Corrección del fallo previo de fixture symlink en macOS (`native/src/policy.rs:187, 199, 217` y `native/tests/http.rs:129`):**
   - En macOS, `tempfile::tempdir()` devuelve rutas bajo `/var/folders/...` donde `/var` → `private/var` es symlink. Los tests ahora canonicalizan `d.path().canonicalize().unwrap()` antes de construir `Policy::new`, resolviendo la causa por la que la primera CI Mac falló antes de compilar el editor.
3. **Empaquetado, firma ad-hoc y verificación `--version` (`scripts/build-macos.sh:36-70`):**
   - Verifica arquitectura `arm64` con `lipo -archs` para cada binario en `Contents/MacOS` (`ApertureCut`, `premiere-relay`, `aperture-config`, `tunnel-client`, `cloudflared`), firma primero los binarios internos y después el bundle `.app`, valida con `codesign --verify --strict --deep --verbose=2`, y ejecuta `"$BIN/ApertureCut" --version` (que en `apps/filmcraft/src/main.rs:238-240` sale limpiamente antes de tocar Keychain, `editor.lock` o `NSAlert`).
4. **Aislamiento de sesión única y desactivación de superficies heredadas (`apps/filmcraft/src/main.rs:253-263, 655-659, 696-697, 730`):**
   - Cuando el ejecutable se llama `ApertureCut` (`aperture_runtime::is_bundle()`), bloquea `~/Library/Application Support/ApertureCut/editor.lock`, redirige `data_dir` a `.../ApertureCut/editor`, desactiva el auto-updater de FilmCraft y desactiva `AgentLink`/`AgentSwitch` de ArtCraft (`agents()` devuelve `Default::default()`), dejando un único gateway autenticado en `127.0.0.1:19790`.

### 4.3 Hallazgos críticos y de integración detectados en Bloque 4
- **[H-INT-01 | P1] Ruptura determinista/latente de CI en `.github/workflows/build-macos.yml:54` por test upstream `export_progress_and_cancel` no actualizado + ausencia de ejecución CI de los nuevos tests de `filmcraft-export` y `filmcraft-engine`:**
  - `crates/automation/src/server/tests.rs:302-305` sigue esperando que un `file.exportMedia` cancelado **borre** `dir.join("b.mp4")` en `< 30 s` (`assert!(t0.elapsed().as_secs() < 30, "partial file still there")`), en contradicción directa con `crates/automation/src/long_job.rs:95-110` que eliminó `remove_partial` para preservar archivos parciales.
  - Además, `.github/workflows/build-macos.yml:54` ejecuta únicamente `-p filmcraft-automation --lib` y omite `-p filmcraft-export --lib` (`exclusive_output_tests`) y `-p filmcraft-engine --lib` (`aperture_guarded_exports_preserve_existing_actual_outputs`).
- **[H-INT-02 | P2] `ApertureConfig.swift` (`supervise()`) no incluye `Contents/MacOS` en `PATH` para `cloudflared` y descarta diagnósticos del túnel (`macos/ApertureConfig.swift:146-160`):**
  - `build-macos.sh:46-50` empaqueta `cloudflared` junto a `tunnel-client` en `Contents/MacOS`, pero `ApertureConfig.swift:154` pasa sólo el `PATH` heredado del proceso padre. Lanzado desde Finder (`PATH=/usr/bin:/bin:/usr/sbin:/sbin`), `Contents/MacOS` no está en `PATH`: si `tunnel-client` invoca `cloudflared` vía `PATH`, falla silenciosamente (`stderr` → `/dev/null`) o, desde terminal, puede ejecutar un `cloudflared` externo no verificado en vez del binario firmado del bundle.
- **[H-INT-03 | P2] `URL.resolvingSymlinksInPath()` en `ApertureConfig.swift:97, 117` reintroduce prefijos symlink `/tmp` y `/var` que `Policy::new` (`native/src/policy.rs:22-39`) rechaza al iniciar el editor:**
  - En macOS, Foundation elimina `/private` de `/private/tmp` y `/private/var` al llamar a `resolvingSymlinksInPath()`. `aperture-config` guarda `/tmp/...` como válido, pero `Policy::new` rechaza el componente symlink `/tmp` y apaga el gateway al arrancar.
- **[H-INT-04 | P2] Reconfiguración `--configure-mcp` con el editor en ejecución no invalida la sesión viva ni permite rotar `localBearer` (`apps/filmcraft/src/main.rs:206, 253`, `macos/ApertureConfig.swift:128-130`):**
  - `configure_requested()` se ejecuta antes de `lock_instance()`, permitiendo guardar cambios en Keychain (p. ej. bajar de `full` a `inspect` o desactivar MCP) mientras una instancia abierta sigue sirviendo con los permisos antiguos y sin opción en UI para regenerar `localBearer`.

---

## Bloque 5 — Matriz de Cobertura Consolidada, Catálogo Formal de Hallazgos y Veredictos

### 5.1 Matriz de cobertura por área prioritaria

| Área prioritaria | Archivos auditados | Estado técnico | Hallazgos asociados |
| :--- | :--- | :--- | :--- |
| **Identidad Git y parche** | `.git/HEAD`, `refs/heads/audit/antigravity-preflight`, `upstreams/filmcraft/.git/HEAD`, `refs/heads/audit/antigravity-integration`, `upstreams.lock.json`, `patches/filmcraft-aperture.patch` | Raíz `25c68776032024321992680105d52b7869e1255d` y fork `8895f3221e6ad047728c21ec39803f707945c991` verificados; árbol del fork consistente con el parche sobre pin `649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0`. | Ninguno |
| **Compilación, manifiestos, lockfiles y CI** | `native/Cargo.toml`, `native/Cargo.lock`, `upstreams/filmcraft/Cargo.toml`, `apps/filmcraft/Cargo.toml`, `patches/filmcraft-aperture.patch:1-525`, `scripts/build-macos.sh`, `.github/workflows/build-macos.yml` | Grafo `--locked` coherente (`rmcp = 3.6.0`, path `../../../../native` exacto, fixture symlink corregido con `canonicalize()`), pero test `export_progress_and_cancel` en `filmcraft-automation` contradice el parche y romperá CI; faltan targets de test en workflow. | **F-01 (P1)** |
| **Duplicación / pérdida de operaciones y Diario** | `native/src/receipts.rs`, `native/src/gateway.rs`, `native/src/relay.rs`, `crates/automation/src/bridge.rs` | Reserva duradera antes del despacho, truncado seguro de cola sin `\n`, fail-closed en corrupción completa, `Pending` → `Unknown` al reabrir, huella `schema: 2` consultada antes de validar rutas, sin replay tras fallo de lectura en `BridgeClient::call`. Límite fijo de 10.000 entradas sin rotación. | **F-08a (P2)** |
| **Éxito falso** | `crates/engine/src/lib.rs`, `crates/engine/src/export_tools.rs`, `crates/automation/src/long_job.rs`, `crates/automation/src/bridge.rs`, `crates/automation/src/server.rs` | `export_tools::export_media` y `long_job::terminal_report` exigen `finished && succeeded && !result.path.is_empty()`, pero `BridgeClient::execute` (`wait: true`) sigue aceptando cualquier `finished` sin `"error"`, alcanzable vía `command_batch` en `Access::Full`. | **F-02 (P1)** |
| **Exportación no destructiva** | `crates/export/src/format.rs`, `output.rs`, `run.rs`, `job.rs`, `mxf_out.rs`, `mkv_out.rs`, `aac_out.rs`, `mp3_out.rs`, `audio_out.rs`, `pcm.rs`, `crates/engine/src/export_tools.rs`, `export_tests.rs` | Todos los escritores de contenedor, audio, GIF, secuencias de imágenes, OP-Atom y sidecars pasan por `validate_output_policy()` + `create_new(true)` cuando `no_overwrite` está activo; bloqueados `sink` en memoria y `output_file` preabierto. En fallos multiarchivo pueden quedar archivos nuevos previos sin sobrescribir existentes. | **F-08c (P2)** |
| **Cancelación** | `native/src/relay.rs`, `native/src/gateway.rs`, `native/src/policy.rs`, `crates/automation/src/long_job.rs`, `crates/automation/src/server/tests.rs` | `long_job.rs` preserva salidas parciales al cancelar, pero `Relay` descarta `RequestContext` (no propaga `notifications/cancelled`), `Gateway` hace drop del futuro en timeout de 600 s / desconexión sin ejecutar `jobs.cancel`, y `PROJECT_COMMANDS` omite `jobs.cancel`. | **F-01 (P1)**, **F-03 (P1)** |
| **Revisión atómica con GUI** | `native/src/gateway.rs`, `crates/automation/src/server.rs`, `crates/ui-egui/src/control.rs` | Serializado entre clientes MCP por mutex del diario, pero `premiere_snapshot` + despacho `engine.execute` no realizan compare-and-execute atómico en el hilo GUI frente a ediciones manuales simultáneas del usuario. | **F-04 (P1)** |
| **Controles de ruta, Runtime y Swift** | `native/src/policy.rs`, `crates/engine/src/commands.rs`, `color.rs`, `interchange.rs`, `presets.rs`, `apps/filmcraft/src/aperture_runtime.rs`, `main.rs`, `macos/ApertureConfig.swift`, `macos/Info.plist` | Rechazo de symlinks/reparse points y hardlinks, `captionSidecar` escalar, extensión de sidecar segura con directorios con punto. Quedan brechas de integración en `PATH` de `cloudflared`, `resolvingSymlinksInPath` sobre `/tmp`/`/var`, auto-detección de secuencia de imágenes por preferencia GUI, reconfiguración en caliente y TOCTOU de ancestros. | **F-05 (P2)**, **F-06 (P2)**, **F-07 (P2)**, **F-08b/c (P2)** |

---

### 5.2 Catálogo detallado de hallazgos (Gravedad, Archivo/Línea, Reproducción, Solución y Pruebas)

#### [F-01] Gravedad: **P1** — Test `export_progress_and_cancel` contradice la preservación de salidas parciales y rompe la suite `filmcraft-automation` en CI; workflow omite tests de `filmcraft-export` y `filmcraft-engine`
- **Archivos y líneas:**
  - `upstreams/filmcraft/crates/automation/src/server/tests.rs:207-210, 270, 302-305`
  - `upstreams/filmcraft/crates/automation/src/long_job.rs:3-4, 95-110`
  - `.github/workflows/build-macos.yml:50-55`
- **Reproducción conceptual:**
  1. Ejecutar el paso de CI `cargo test --locked --release --manifest-path upstreams/filmcraft/Cargo.toml --target aarch64-apple-darwin -p filmcraft-automation --lib` (`.github/workflows/build-macos.yml:54`).
  2. `server::tests::export_progress_and_cancel` lanza `file.exportMedia` de 20 s hacia `dir.join("b.mp4")`, espera la primera notificación `notifications/progress` (emitida tras codificar el primer lote; a partir de 16 fotogramas `Exporter::open_mux` en `crates/export/src/job.rs:85, 729-732` ya ha creado `b.mp4` en disco) y envía `notifications/cancelled`.
  3. `FilmcraftMcp::run_long` cancela el job y preserva `b.mp4` en disco conforme a la nueva política no destructiva (`long_job.rs:96-109`).
  4. El test entra en `while dir.join("b.mp4").exists() { assert!(t0.elapsed().as_secs() < 30, "partial file still there"); ... }` (`server/tests.rs:302-305`), agota 30 s y aborta con pánico `"partial file still there"`.
- **Solución recomendada:**
  1. Actualizar `crates/automation/src/server/tests.rs:207-210, 270, 302-305` para verificar el contrato vigente: tras `notifications/cancelled`, el job alcanza `finished == true` con `result.error == "cancelled"`, no se emite respuesta JSON-RPC al request cancelado (comportamiento RMCP), y cualquier archivo preexistente o parcial **no es eliminado por barrido de directorio** (además de añadir un archivo centinela `b.srt` / `b.mp4` para probar preservación).
  2. Ampliar `.github/workflows/build-macos.yml:54` para ejecutar también:
     - `cargo test --locked --release --manifest-path upstreams/filmcraft/Cargo.toml --target aarch64-apple-darwin -p filmcraft-export --lib exclusive_output_tests`
     - `cargo test --locked --release --manifest-path upstreams/filmcraft/Cargo.toml --target aarch64-apple-darwin -p filmcraft-engine --lib aperture_guarded_exports_preserve_existing_actual_outputs`
- **Pruebas requeridas:**
  - Ejecución real acreditada de `cargo test -p filmcraft-automation --lib`, `-p filmcraft-export --lib` y `-p filmcraft-engine --lib aperture_guarded_exports_preserve_existing_actual_outputs` pasando al 100%, regenerando `patches/filmcraft-aperture.patch`.

---

#### [F-02] Gravedad: **P1** — Éxito terminal falso en `BridgeClient::execute` (`wait: true`) permite sellar `Outcome::Complete` sin reporte terminal positivo
- **Archivos y líneas:**
  - `upstreams/filmcraft/crates/automation/src/bridge.rs:88-108` (lógica) y `bridge.rs:333, 390-410` (fixtures)
  - `upstreams/filmcraft/crates/automation/src/server.rs:381-405` (`command_batch`)
  - `native/src/policy.rs:91` y `native/src/gateway.rs:150-153`
- **Reproducción conceptual:**
  1. Con el editor configurado en `Access::Full`, un cliente MCP invoca `command_batch` con `steps: [{"id": "file.exportMedia", "params": {"path": "/Users/.../out.mov", "wait": true}}]`.
  2. `FilmcraftMcp::command_batch` (`server.rs:389`) llama a `self.run_on` → `BridgeClient::execute` (`bridge.rs:79-108`), eludiendo `FilmcraftMcp::run_long`.
  3. Si el job en `jobs.list` aparece con `finished: true`, `succeeded: false` (o sin `succeeded`) y `result: null` / `{}` sin clave string `"error"`, `BridgeClient::execute` no valida `succeeded == true` ni `result["path"]` no vacío, devolviendo `Ok(start)`.
  4. `Gateway::call_tool` recibe `is_error != Some(true)` y persiste `Outcome::Complete` en `operations.jsonl`, convirtiendo un fallo o estado incierto en éxito confirmado e idempotente.
- **Solución recomendada:**
  - Extraer la validación `terminal_report(&j)` (exigiendo `j["finished"] == true`, `j["succeeded"] == true`, ausencia de `j["result"]["error"]` y `j["result"]["path"].as_str().is_some_and(|p| !p.is_empty())`) a una función compartida en `filmcraft_automation` (p. ej. `crate::long_job::terminal_report`) e invocarla en `BridgeClient::execute` (`bridge.rs:94-101`) antes de devolver `Ok(start)`.
  - Actualizar `fake_app_with` en `bridge.rs:333` y los tests `a_blocking_export_is_polled_as_a_job` / `a_polled_export_reports_its_offline_media` (`bridge.rs:391, 406`) para incluir `"succeeded": result.get("error").is_none()` y `"path": "/tmp/out.mov"` en el reporte simulado.
- **Pruebas requeridas:**
  - Test unitario en `bridge::tests` verificando que `finished: true` con `succeeded: false` o `result: {}` / `result: {"frames": 10}` (sin `path`) devuelve `Err` con `"outcome unknown"` en `BridgeClient::execute`.

---

#### [F-03] Gravedad: **P1** — Cancelación rota en `Relay` y en timeout/drop de `Gateway` deja exportaciones huérfanas corriendo en segundo plano sin `jobs.cancel`
- **Archivos y líneas:**
  - `native/src/relay.rs:38-46`
  - `native/src/gateway.rs:108, 145-159`
  - `upstreams/filmcraft/crates/automation/src/long_job.rs:88-110`
  - `native/src/policy.rs:14-20`
- **Reproducción conceptual:**
  1. **Vía timeout de 600 s o desconexión HTTP:** Un cliente en `Access::Project` lanza `command_run` con `file.exportMedia` (`policy.rs:145` fuerza `wait: true`). La exportación 4K supera 600 s (o el cliente HTTP cierra la conexión). En `gateway.rs:145`, `tokio::time::timeout(Duration::from_secs(600), self.inner.call_tool(req, ctx)).await` descarta (drop) el futuro `self.inner.call_tool` sin cancelar `ctx.ct`. El bloque post-`select!` de `FilmcraftMcp::run_long` (`long_job.rs:96`, que envía `jobs.cancel`) jamás se ejecuta. `Gateway` registra `Outcome::Unknown`, libera el mutex `self.ledger`, y el hilo `filmcraft-export` sigue renderizando y escribiendo archivos en segundo plano sin supervisión.
  2. **Vía `premiere-relay` (Codex STDIO):** Codex envía `notifications/cancelled` al relay. `Relay::call_tool` (`relay.rs:38`) ignora `_: RequestContext<RoleServer>`, por lo que no observa `ctx.ct.cancelled()` ni reenvía la cancelación al gateway HTTP; la llamada queda bloqueada hasta 615 s.
  3. **Sin vía de parada manual en `Access::Project`:** El agente intenta detener el job llamando `command_run` con `id: "jobs.cancel"`, pero `policy.rs:14-20` (`PROJECT_COMMANDS`) sólo permite `jobs.list` y rechaza `jobs.cancel`.
- **Solución recomendada:**
  1. En `Gateway::call_tool` (`native/src/gateway.rs:145`), no usar `tokio::time::timeout` directo sobre `self.inner.call_tool`. Usar un temporizador que dispare `ctx.ct.cancel()` a los 600 s mientras sigue esperando (con un margen acotado de cierre, p. ej. 65 s) a que `self.inner.call_tool` ejecute `jobs.cancel` y retorne; además, instalar un guard `Drop` cuando la operación quede `Pending` que marque `Outcome::Unknown` (o dispare `ctx.ct.cancel()`) si Axum cancela la tarea HTTP por desconexión.
  2. En `FilmcraftMcp::run_long` (`long_job.rs:68`), proteger el `job` iniciado con un guard `Drop` que, si `run_long` es abortado antes de observar `finished == true`, despache `jobs.cancel` de mejor esfuerzo en segundo plano.
  3. En `Relay::call_tool` (`native/src/relay.rs:38-46`), observar `ctx.ct.cancelled()` con `tokio::select!` y propagar `notify_cancelled` al servicio cliente RMCP (o cerrar el request activo liberando `self.connection`).
  4. Evaluar incluir `"jobs.cancel"` (validando que sólo reciba `{"job": u64}` sin claves de ruta) en `PROJECT_COMMANDS` (`native/src/policy.rs:20`).
- **Pruebas requeridas:**
  - Test asíncrono en `native/tests/http.rs` con un `MockEditor` lento donde el timeout del gateway verifique que `ctx.ct.is_cancelled()` se activó antes de descartar `inner.call_tool` y que el recibo queda en `Outcome::Unknown`.
  - Test en `long_job` verificando que el drop del futuro `run_long` dispara `jobs.cancel`.

---

#### [F-04] Gravedad: **P1** — Preflight de `expected_revision` en `Gateway` no es atómico con ediciones manuales simultáneas en la GUI
- **Archivos y líneas:**
  - `native/src/gateway.rs:28-39, 139-145`
  - `upstreams/filmcraft/crates/automation/src/server.rs:296-307`
  - `upstreams/filmcraft/crates/ui-egui/src/control.rs:648-657`
- **Reproducción conceptual:**
  1. El agente llama a `premiere_snapshot` y obtiene `revision = "<session>:<sha256(doc_0)>"`.
  2. El agente envía `command_run` (`timeline.razor`) con `expected_revision = revision`.
  3. `Gateway::call_tool` ejecuta `self.snapshot` (`gateway.rs:141`), que hace `project.inspect` y `sequence.inspect` (`server.rs:298-303`) y comprueba que el hash sigue siendo `doc_0`.
  4. Antes de que el tercer mensaje TCP `engine.execute` (`control.rs:648`) sea procesado en el frame de `egui`, el usuario humano pulsa `Cmd+Z`, borra un clip o cambia de proyecto en la ventana de ApertureCut.
  5. `control::handle` ejecuta `timeline.razor` directamente sobre el nuevo estado sin verificar la revisión esperada, mutando el proyecto equivocado y grabando `Outcome::Complete`.
- **Solución recomendada:**
  - Exponer en `Session` / `control.rs` un contador monotónico de mutación o hash de revisión en el hilo GUI (p. ej. combinando `session.document_epoch`, longitud/tope de `history` y estado de secuencia activa, o calculando el digest canónico de `doc_inspect` dentro de un único método de control `engine.executeIfRevision { command, params, expectedDigest }`).
  - Hacer que `premiere_snapshot` obtenga ese token/digest atómico de una sola llamada al hilo GUI y que `control.rs` rechace `engine.executeIfRevision` en el mismo turno del hilo GUI si el estado cambió antes de invocar el comando, sin mutar `app.session`.
- **Pruebas requeridas:**
  - Test de integración en `control.rs` / `gateway` donde una mutación local simulada entre `premiere_snapshot` y `engine.executeIfRevision` aborte la ejecución con error de revisión obsoleta y `0` cambios aplicados en `Session`.

---

#### [F-05] Gravedad: **P2** — Supervisor del túnel (`ApertureConfig.swift`) no antepone `Contents/MacOS` a `PATH` para `cloudflared` y oculta errores de arranque
- **Archivos y líneas:**
  - `macos/ApertureConfig.swift:139-160`
  - `scripts/build-macos.sh:46-50`
  - `upstreams/filmcraft/apps/filmcraft/src/aperture_runtime.rs:72-81`
- **Reproducción conceptual:**
  1. Empaquetar `ApertureCut.app` con `scripts/build-macos.sh` (que copia `tunnel-client` y `cloudflared` en `ApertureCut.app/Contents/MacOS/`) en un Mac limpio sin `cloudflared` instalado en `/usr/bin`.
  2. Activar *Enable OpenAI Secure MCP Tunnel* y abrir `ApertureCut.app` desde Finder (`PATH=/usr/bin:/bin:/usr/sbin:/sbin`).
  3. `aperture-config --tunnel-supervise` lanza `Contents/MacOS/tunnel-client` heredando `PATH` sin `Contents/MacOS` y con `stderr` en `/dev/null`. Si `tunnel-client` invoca `cloudflared` mediante `PATH`, falla inmediatamente sin registro visible, o en lanzamientos desde terminal ejecuta un `cloudflared` externo no verificado.
- **Solución recomendada:**
  - En `ApertureConfig.swift:154`, fijar `env["PATH"] = executable.path + ":" + (env["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin")` para garantizar prioridad absoluta al `cloudflared` firmado y verificado por SHA-256 dentro del bundle.
  - Redirigir `stderr` del supervisor/cliente de túnel a un log rotado en `~/Library/Application Support/ApertureCut/editor/Logs/tunnel.log` (redactando credenciales o asegurando que nunca imprima variables de entorno) y verificar que `health.url` llega a crearse.
- **Pruebas requeridas:**
  - Prueba en macOS ARM64 lanzando `aperture-config --tunnel-supervise` con `PATH=/usr/bin:/bin` y verificando resolución efectiva de `Contents/MacOS/cloudflared` y limpieza de procesos hijos al cerrar stdin.

---

#### [F-06] Gravedad: **P2** — `URL.resolvingSymlinksInPath()` en Swift devuelve `/tmp` y `/var` sin `/private`, provocando rechazo posterior en `Policy::new`
- **Archivos y líneas:**
  - `macos/ApertureConfig.swift:97, 117`
  - `native/src/policy.rs:22-39, 47-54`
  - `upstreams/filmcraft/apps/filmcraft/src/aperture_runtime.rs:85-87`
- **Reproducción conceptual:**
  1. En macOS, el operador aprueba en `aperture-config` una carpeta bajo `/tmp/proyecto` o `/var/folders/...` (o un symlink que apunte a `/private/tmp/proyecto`).
  2. `URL(fileURLWithPath:).resolvingSymlinksInPath()` en Foundation recorta `/private` y guarda `/tmp/proyecto` en Keychain con alerta `"Saved"`.
  3. Al abrir `ApertureCut`, `Policy::new` llama a `real_without_links("/tmp/proyecto")`, detecta que `/tmp` es symlink (`policy.rs:31`) y deshabilita todo el gateway MCP (`"invalid approved folders; gateway disabled"`).
- **Solución recomendada:**
  - Reemplazar `resolvingSymlinksInPath()` en `ApertureConfig.swift:97, 117` por `Darwin.realpath(path, nil)` (liberando el buffer C con `free`), que produce exactamente la misma ruta física canónica (`/private/tmp/...`, `/private/var/...`) que `std::fs::canonicalize` en Rust.
- **Pruebas requeridas:**
  - Prueba en macOS pasando `/tmp/<dir>` al validador Swift y verificando que la ruta emitida por `--load` es aceptada por `aperture_native::Policy::new`.

---

#### [F-07] Gravedad: **P2** — Auto-detección de secuencias de imágenes en `file.import` evita `Policy::existing_media` cuando `prefs.media.import_image_sequences` es `true`
- **Archivos y líneas:**
  - `upstreams/filmcraft/crates/engine/src/commands.rs:1182-1206`
  - `native/src/policy.rs:112-123`
- **Reproducción conceptual:**
  1. El usuario activa *Settings ▸ Media ▸ Import image sequences* en las preferencias de la GUI (`s.prefs.media.import_image_sequences = true`).
  2. En una carpeta aprobada `/Users/editor/approved/` existe `shot000.png` (archivo regular válido) y `shot001.png` (symlink o hardlink a un archivo fuera de `approved_roots`).
  3. Un agente en modo `Access::Project` llama a `media_import` con `paths: ["/Users/editor/approved/shot000.png"]` (sin `image_sequence: true`).
  4. `Policy::validate_import` valida únicamente `shot000.png`. En `commands.rs:1183, 1197`, `detect` evalúa a `true` (`!as_sequence && s.prefs.media.import_image_sequences && paths.len() == 1`) e importa toda la secuencia numerada (`shot001.png`, …) sin pasar por `real_without_links` ni por el filtro de hardlinks.
- **Solución recomendada:**
  - Añadir un parámetro interno booleano en `file.import` (p. ej. `apertureExplicitFilesOnly: true`) inyectado por `Policy::validate_import` (`native/src/policy.rs:112-123`) para que `import_paths` (`commands.rs:1183`) fuerce `as_sequence = false` y `detect = false` en importaciones acotadas a proyecto.
- **Pruebas requeridas:**
  - Test en `crates/engine` con `s.prefs.media.import_image_sequences = true` y `apertureExplicitFilesOnly = true` verificando que importar `shot000.png` importa un único still y no abre `shot001.png`.

---

#### [F-08] Gravedad: **P2** — Límites operativos de diario permanente (10.000 ops), reconfiguración `--configure-mcp` en caliente sin rotación de token, y carreras residuales TOCTOU / multiarchivo
- **Archivos y líneas:**
  - **8a (Diario):** `native/src/receipts.rs:104`, `native/src/gateway.rs:151`, `upstreams/filmcraft/apps/filmcraft/src/aperture_runtime.rs:89`
  - **8b (Configuración/Keychain):** `upstreams/filmcraft/apps/filmcraft/src/main.rs:206, 253`, `macos/ApertureConfig.swift:128-130`
  - **8c (TOCTOU ancestros y fallo parcial multiarchivo):** `native/src/policy.rs:22-39, 79-88`, `upstreams/filmcraft/crates/engine/src/export_tools.rs:574`, `upstreams/filmcraft/crates/export/src/mxf_out.rs:134-155`, `upstreams/filmcraft/crates/export/src/run.rs:250-268`
- **Reproducción conceptual:**
  - **8a:** Tras 10.000 mutaciones acumuladas a lo largo de múltiples sesiones en `operations.jsonl`, `self.receipts.len() >= 10_000` bloquea permanentemente `Ledger::reserve` con `Reservation::Full` (y el archivo puede crecer hasta ~2,6 GiB al guardar resultados de hasta 256 KiB).
  - **8b:** Ejecutar `open -na ApertureCut.app --args --configure-mcp` mientras `ApertureCut` está abierto guarda `localEnabled = false` o `access = "inspect"` en Keychain con mensaje `"Saved"`, pero la instancia activa sigue aceptando peticiones con `Access::Full` y el mismo `localBearer` hasta que se cierre; tampoco existe opción en UI para rotar `localBearer`.
  - **8c:** Un proceso local concurrente puede reemplazar un subdirectorio aprobado por un symlink entre `Policy::validate` y `OpenOptions::open` en el motor (límite no-sandbox), y si una exportación multiarchivo con `apertureNoOverwrite: true` (sidecar + audio/vídeo, OP-Atom o secuencia de stills) colisiona en un segundo archivo preexistente, aborta sin sobrescribir el existente pero deja en disco el sidecar o los primeros fotogramas recién creados.
- **Solución recomendada:**
  - **8a:** Compactar/rotar `operations.jsonl` al abrir `Ledger::open` (conservando las últimas N operaciones y todos los estados `Unknown`, archivando el resto en `operations.<epoch>.jsonl`).
  - **8b:** Comprobar `editor.lock` (`try_lock`) dentro de `--configure-mcp` para bloquear el guardado en caliente o advertir explícitamente que hay un editor activo con permisos anteriores, y añadir un botón *"Rotate local token"* en `ApertureConfig.swift`.
  - **8c:** Documentar explícitamente el alcance no-sandbox (ya reflejado en `README.md:20` y `ApertureConfig.swift:88`), y en exportaciones con sidecar posponer `write_sidecar` o pre-reservar los handles `create_new(true)` del contenedor principal antes de emitir el sidecar.
- **Pruebas requeridas:**
  - Test de rotación/compactación de `Ledger::open` superando 10.000 entradas históricas; test de colisión en contenedor principal con `captionSidecar: "srt"` verificando si se evita dejar sidecar huérfano.

---

## 6. Veredictos Explícitos Separados

Regla aplicada: **P0/P1 no resuelto = `FAIL`; evidencia esencial ausente = `BLOCKED`.**

### 6.1 Preflight Estático: **`FAIL`**
- **Justificación:** Aunque los commits locales (`25c68776032024321992680105d52b7869e1255d` en raíz y `8895f3221e6ad047728c21ec39803f707945c991` en `upstreams/filmcraft`), el parche `patches/filmcraft-aperture.patch`, el grafo `Cargo.lock` (`--locked`), el diario duradero (`receipts.rs`), el orden de consulta de recibos (`gateway.rs`), la corrección del fixture symlink (`policy.rs`) y la creación exclusiva `create_new(true)` en todos los escritores de exportación son sólidos, **persisten cuatro hallazgos P1 no resueltos en el código y suite actuales**:
  1. **F-01 (P1):** `crates/automation/src/server/tests.rs:302-305` (`export_progress_and_cancel`) exige el borrado del archivo parcial cancelado que `long_job.rs` ahora preserva, provocando fallo en el paso `FilmCraft automation regression tests` de `.github/workflows/build-macos.yml:54` (además de no ejecutar en CI los nuevos tests de `filmcraft-export` y `filmcraft-engine`).
  2. **F-02 (P1):** `BridgeClient::execute` (`crates/automation/src/bridge.rs:88-108`) carece de validación de reporte terminal positivo (`succeeded == true` y `result.path` no vacío), permitiendo éxito falso y recibo `Outcome::Complete` vía `command_batch` en modo `Access::Full`.
  3. **F-03 (P1):** Cancelación incompleta de extremo a extremo (`Relay` ignora `RequestContext`/`ctx.ct`, `Gateway` hace drop en timeout de 600 s o desconexión sin disparar `jobs.cancel`, y `PROJECT_COMMANDS` no permite `jobs.cancel`), dejando exportaciones huérfanas escribiendo en segundo plano tras liberar el candado del gateway.
  4. **F-04 (P1):** El preflight `expected_revision` en `Gateway` no es una operación compare-and-execute atómica en el hilo GUI (`control.rs`), permitiendo condiciones de carrera frente a ediciones manuales simultáneas del operador.

### 6.2 Release: **`FAIL`** *(con condición concurrente **`BLOCKED`** por evidencia dinámica esencial no acreditada)*
- **Justificación primaria (`FAIL`):** Presencia de los cuatro hallazgos **P1** no resueltos (**F-01, F-02, F-03, F-04**) y los cuatro hallazgos **P2** de integración/operación (**F-05..F-08**), en consonancia con el propio `docs/AUDIT-CHECKPOINT.md:3` (`NOT RELEASE READY`).
- **Impedimentos concurrentes de evidencia (`BLOCKED` incluso tras corregir F-01..F-04):**
  1. Resultados de ejecución real de la suite de regresión del motor (`filmcraft-engine`, `filmcraft-export`, `filmcraft-automation`) sobre el árbol actual aún no acreditados.
  2. Compilación, enlazado, empaquetado `.app`, firma ad-hoc y verificación en macOS 27 ARM64 real aún no completados tras el fallo temprano del fixture symlink en la primera CI.
  3. Integración real en macOS de `aperture-config` con Keychain, diálogo AppKit, `premiere-relay` (STDIO ↔ HTTP loopback) y supervisión real de `tunnel-client` v0.0.22 + `cloudflared` aún no probada de extremo a extremo.

