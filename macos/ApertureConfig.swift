import AppKit
import Foundation
import Security
import Darwin

// Private MCP configuration belongs to the current macOS user, stored as a
// plain-text 0600 JSON file in ~/Library/Application Support/ApertureCut/mcp-settings.json
// by explicit operator design (no Keychain dependency).

struct Settings: Codable, Equatable {
    var localEnabled: Bool
    var access: String
    var approvedRoots: [String]
    var tunnelEnabled: Bool
    var tunnelId: String
    var runtimeKey: String
    var localBearer: String

    init(
        localEnabled: Bool = false,
        access: String = "inspect",
        approvedRoots: [String] = [],
        tunnelEnabled: Bool = false,
        tunnelId: String = "",
        runtimeKey: String = "",
        localBearer: String = ""
    ) {
        self.localEnabled = localEnabled
        self.access = access
        self.approvedRoots = approvedRoots
        self.tunnelEnabled = tunnelEnabled
        self.tunnelId = tunnelId
        self.runtimeKey = runtimeKey
        self.localBearer = localBearer
    }
}

struct RuntimeSettings: Encodable {
    let localEnabled: Bool
    let access: String
    let approvedRoots: [String]
    let tunnelEnabled: Bool
    let localBearer: String
}

#if APERTURE_CONFIG_TESTS
struct TestApplyInput: Decodable {
    let localEnabled: Bool
    let access: String
    let approvedRoots: [String]
    let tunnelEnabled: Bool
    let tunnelId: String
    let runtimeKey: String
    let rotateToken: Bool?
}
#endif

private let maxSettingsBytes = 65_536

enum ConfigError: Error {
    case invalid(String)
    case unsafeFile(String)
    case leaseRequired(String)
    case io(String)
    case random
    case cancelled

    var userMessage: String {
        switch self {
        case .invalid(let msg), .unsafeFile(let msg), .leaseRequired(let msg), .io(let msg):
            return msg
        case .random:
            return L.randomFailure
        case .cancelled:
            return L.cancelledMessage
        }
    }
}

enum UILang: String {
    case en, es, ja, it
}

func currentLang() -> UILang {
    let candidates: [String]
    if let env = ProcessInfo.processInfo.environment["APERTURE_LANG"], !env.isEmpty {
        candidates = [env] + Locale.preferredLanguages
    } else {
        candidates = Locale.preferredLanguages
    }
    for raw in candidates {
        let lower = raw.lowercased()
        if lower.hasPrefix("es") { return .es }
        if lower.hasPrefix("ja") { return .ja }
        if lower.hasPrefix("it") { return .it }
        if lower.hasPrefix("en") { return .en }
    }
    return .en
}

struct L {
    static var lang: UILang { currentLang() }

    static func pick(_ en: String, es: String, ja: String, it: String) -> String {
        switch lang {
        case .en: return en
        case .es: return es
        case .ja: return ja
        case .it: return it
        }
    }

    static var windowTitle: String {
        pick("ApertureCut · Premiere MCP Setup",
             es: "ApertureCut · Configuración de Premiere MCP",
             ja: "ApertureCut · Premiere MCP 設定",
             it: "ApertureCut · Configurazione Premiere MCP")
    }
    static var windowIntro: String {
        pick("Configure what AI agents may do while ApertureCut is open. Settings are saved in ~/Library/Application Support/ApertureCut/mcp-settings.json (permissions 0600, current user only). Project mode restricts commands and folders but is not an OS sandbox. No background daemon starts at login.",
             es: "Configura qué pueden hacer los agentes mientras ApertureCut esté abierto. Los ajustes se guardan en ~/Library/Application Support/ApertureCut/mcp-settings.json (permisos 0600, solo tu usuario). El modo Proyecto restringe comandos y carpetas, pero no es un sandbox del sistema. Ningún servicio arranca al iniciar sesión.",
             ja: "ApertureCut の起動中に AI エージェントへ許可する操作を設定します。設定は ~/Library/Application Support/ApertureCut/mcp-settings.json（権限 0600・現在のユーザー専用）に保存されます。プロジェクトモードはコマンドとフォルダを制限しますが、OS サンドボックスではありません。ログイン時に常駐プロセスは起動しません。",
             it: "Configura ciò che gli agenti IA possono fare mentre ApertureCut è aperto. Le impostazioni vengono salvate in ~/Library/Application Support/ApertureCut/mcp-settings.json (permessi 0600, solo utente corrente). La modalità Progetto limita comandi e cartelle ma non è una sandbox di sistema. Nessun servizio si avvia al login.")
    }
    static var enableLocal: String {
        pick("Enable local Premiere MCP (127.0.0.1:19790)",
             es: "Habilitar Premiere MCP local (127.0.0.1:19790)",
             ja: "ローカル Premiere MCP を有効にする (127.0.0.1:19790)",
             it: "Abilita Premiere MCP locale (127.0.0.1:19790)")
    }
    static var accessLabel: String {
        pick("Access mode:",
             es: "Modo de acceso:",
             ja: "アクセスモード:",
             it: "Modalità di accesso:")
    }
    static var accessChoices: [String] {
        [
            pick("Inspect only (read-only)", es: "Solo inspección (lectura)", ja: "検査のみ（読み取り専用）", it: "Sola ispezione (sola lettura)"),
            pick("Project operations (scoped folders)", es: "Operaciones de proyecto (carpetas aprobadas)", ja: "プロジェクト操作（承認フォルダ限定）", it: "Operazioni di progetto (cartelle approvate)"),
            pick("Full editor access (requires confirmation)", es: "Acceso completo al editor (requiere confirmación)", ja: "エディタへのフルアクセス（確認が必要）", it: "Accesso completo all'editor (richiede conferma)")
        ]
    }
    static var foldersLabel: String {
        pick("Approved media folders (one absolute folder path per line):",
             es: "Carpetas multimedia aprobadas (una ruta absoluta por línea):",
             ja: "承認済みメディアフォルダ（1行に1つの絶対パス）:",
             it: "Cartelle multimediali approvate (un percorso assoluto per riga):")
    }
    static var foldersPlaceholder: String {
        pick("/Users/you/Movies/ProjectMedia",
             es: "/Users/tu_usuario/Movies/Proyecto",
             ja: "/Users/you/Movies/ProjectMedia",
             it: "/Users/utente/Movies/Progetto")
    }
    static var rotateToken: String {
        pick("Rotate local MCP token on save",
             es: "Rotar token local de MCP al guardar",
             ja: "保存時にローカル MCP トークンを再生成する",
             it: "Ruota il token MCP locale al salvataggio")
    }
    static var enableTunnel: String {
        pick("Enable remote connection via OpenAI Secure MCP Tunnel (optional)",
             es: "Habilitar conexión remota mediante OpenAI Secure MCP Tunnel (opcional)",
             ja: "OpenAI Secure MCP Tunnel によるリモート接続を有効にする（任意）",
             it: "Abilita connessione remota tramite OpenAI Secure MCP Tunnel (opzionale)")
    }
    static var tunnelIdPlaceholder: String {
        pick("OpenAI Tunnel ID (optional unless tunnel is enabled)",
             es: "Tunnel ID de OpenAI (opcional salvo que actives el túnel)",
             ja: "OpenAI Tunnel ID（トンネル有効時は必須）",
             it: "OpenAI Tunnel ID (opzionale salvo attivazione tunnel)")
    }
    static var runtimeKeyEmptyPlaceholder: String {
        pick("Runtime API Key",
             es: "Runtime API Key",
             ja: "Runtime API Key",
             it: "Runtime API Key")
    }
    static var runtimeKeyRetainPlaceholder: String {
        pick("Saved for current Tunnel ID; leave empty to retain (cleared if Tunnel ID changes)",
             es: "Guardada para el Tunnel ID actual; déjala vacía para conservarla (se borra si cambia el Tunnel ID)",
             ja: "現在の Tunnel ID 用に保存済み（空欄で維持・Tunnel ID 変更時は消去）",
             it: "Salvata per l'attuale Tunnel ID; lascia vuoto per mantenerla (rimossa se cambia Tunnel ID)")
    }
    static func chatGPTDesktopLabel(_ status: String) -> String {
        pick("ChatGPT desktop app: \(status) (no auto-registration; tunnel is not pre-validated here)",
             es: "App ChatGPT de escritorio: \(status) (sin autorregistro; el túnel no se valida automáticamente aquí)",
             ja: "ChatGPT デスクトップアプリ: \(status)（自動登録なし・保存時にトンネル疎通は検証されません）",
             it: "App desktop ChatGPT: \(status) (nessuna registrazione automatica; il tunnel non viene pre-validato qui)")
    }
    static var saveButton: String {
        pick("Save", es: "Guardar", ja: "保存", it: "Salva")
    }
    static var cancelButton: String {
        pick("Cancel", es: "Cancelar", ja: "キャンセル", it: "Annulla")
    }
    static var chooseFolderButton: String {
        pick("Choose folder…", es: "Elegir carpeta…", ja: "フォルダを選択…", it: "Scegli cartella…")
    }
    static var viewInstructionsButton: String {
        pick("Connection instructions…", es: "Instrucciones de conexión…", ja: "接続手順…", it: "Istruzioni di connessione…")
    }
    static var confirmTitle: String {
        pick("Confirm elevated agent access",
             es: "Confirmar acceso elevado para agentes",
             ja: "エージェント権限の確認",
             it: "Conferma accesso elevato per gli agenti")
    }
    static var confirmFullBody: String {
        pick("Full editor access lets connected agents run all editor commands and UI controls, including file reads and writes available to ApertureCut. Enable Full access?",
             es: "El acceso completo permite a los agentes conectados ejecutar todos los comandos y controles de interfaz del editor, incluidas lecturas y escrituras de archivos disponibles para ApertureCut. ¿Habilitar acceso completo?",
             ja: "フルアクセスを許可すると、接続されたエージェントが ApertureCut で利用可能なファイルの読み書きを含むすべてのコマンドと UI 操作を実行できます。有効にしますか？",
             it: "L'accesso completo consente agli agenti connessi di eseguire tutti i comandi e controlli UI dell'editor, incluse letture e scritture di file disponibili ad ApertureCut. Abilitare l'accesso completo?")
    }
    static var confirmTunnelBody: String {
        pick("Enabling OpenAI Secure MCP Tunnel allows authorized clients in your OpenAI workspace to reach the open ApertureCut editor with the selected access mode. Enable tunnel?",
             es: "Habilitar OpenAI Secure MCP Tunnel permite que clientes autorizados de tu espacio de trabajo de OpenAI accedan al editor ApertureCut abierto con el modo de acceso elegido. ¿Habilitar túnel?",
             ja: "OpenAI Secure MCP Tunnel を有効にすると、承認された OpenAI ワークスペースのクライアントが選択したアクセスモードで起動中の ApertureCut に接続できます。有効にしますか？",
             it: "L'attivazione di OpenAI Secure MCP Tunnel consente ai client autorizzati del tuo workspace OpenAI di accedere all'editor ApertureCut aperto con la modalità selezionata. Abilitare il tunnel?")
    }
    static var enableButton: String {
        pick("Enable", es: "Habilitar", ja: "有効にする", it: "Abilita")
    }
    static var backButton: String {
        pick("Back", es: "Volver", ja: "戻る", it: "Indietro")
    }
    static var busyTitle: String {
        pick("ApertureCut is open",
             es: "ApertureCut está abierto",
             ja: "ApertureCut が起動中です",
             it: "ApertureCut è aperto")
    }
    static var busyBody: String {
        pick("Quit ApertureCut before changing Premiere MCP settings.",
             es: "Cierra ApertureCut antes de cambiar la configuración de Premiere MCP.",
             ja: "Premiere MCP の設定を変更する前に ApertureCut を終了してください。",
             it: "Chiudi ApertureCut prima di modificare le impostazioni di Premiere MCP.")
    }
    static var invalidConfigTitle: String {
        pick("Check MCP settings",
             es: "Revisa la configuración de MCP",
             ja: "MCP 設定を確認してください",
             it: "Controlla le impostazioni MCP")
    }
    static var existingConfigErrorTitle: String {
        pick("Existing MCP settings could not be loaded",
             es: "No se pudo cargar la configuración MCP existente",
             ja: "既存の MCP 設定を読み込めませんでした",
             it: "Impossibile caricare le impostazioni MCP esistenti")
    }
    static var resetReconfigureButton: String {
        pick("Reconfigure from scratch",
             es: "Reconfigurar desde cero",
             ja: "最初から再設定する",
             it: "Riconfigura da zero")
    }
    static var retryButton: String {
        pick("Retry", es: "Reintentar", ja: "再試行", it: "Riprova")
    }
    static var savedTitle: String {
        pick("Premiere MCP settings saved",
             es: "Configuración de Premiere MCP guardada",
             ja: "Premiere MCP 設定を保存しました",
             it: "Impostazioni Premiere MCP salvate")
    }
    static var copyInstructionsButton: String {
        pick("Copy instructions", es: "Copiar instrucciones", ja: "手順をコピー", it: "Copia istruzioni")
    }
    static var doneButton: String {
        pick("Done", es: "Listo", ja: "完了", it: "Fine")
    }
    static var randomFailure: String {
        pick("Secure random generator is unavailable.",
             es: "El generador aleatorio seguro no está disponible.",
             ja: "安全な乱数生成器を利用できません。",
             it: "Il generatore casuale sicuro non è disponibile.")
    }
    static var cancelledMessage: String {
        pick("Configuration cancelled.",
             es: "Configuración cancelada.",
             ja: "設定がキャンセルされました。",
             it: "Configurazione annullata.")
    }

    static func instructionsText(relayPath: String) -> String {
        let quoted = shellQuote(relayPath)
        switch lang {
        case .es:
            return """
            Conexión local MCP (Codex / clientes MCP por STDIO)
            • Nombre del servidor: Premiere
            • Transporte: STDIO
            • Comando (ruta absoluta): \(relayPath)
            • Argumentos (args): (vacío)
            • Variables de entorno (env): (vacío)
            • Directorio de trabajo (cwd): (vacío)

            Comando rápido para Codex CLI:
              codex mcp add Premiere -- \(quoted)

            Orden de uso:
            1. Abre ApertureCut primero (MCP solo escucha mientras el editor está abierto).
            2. Conecta el cliente MCP y actualiza las herramientas (refresh tools). Si rotaste el token, reinicia primero la conexión Premiere (proceso premiere-relay).
            3. Para volver a configurar sin Terminal, cierra ApertureCut primero y abre «ApertureCut MCP Setup».

            Conexión remota (opcional):
            • Usa OpenAI Secure MCP Tunnel con el Tunnel ID y la Runtime API Key de tu espacio de trabajo.
            • Guardar estos ajustes no registra conectores automáticamente en ChatGPT ni acredita la conexión remota del túnel; selecciona el conector personalizado manualmente en ChatGPT.
            """
        case .ja:
            return """
            ローカル MCP 接続（Codex / STDIO 対応 MCP クライアント）
            • サーバー名 (Name): Premiere
            • トランスポート (Transport): STDIO
            • コマンド（絶対パス）: \(relayPath)
            • 引数 (args): （空欄）
            • 環境変数 (env): （空欄）
            • 作業ディレクトリ (cwd): （空欄）

            Codex CLI 登録コマンド例:
              codex mcp add Premiere -- \(quoted)

            利用手順:
            1. 先に ApertureCut を開いてください（MCP はエディタ起動中のみ有効です）。
            2. MCP に接続し、ツール一覧を更新（refresh tools）してください。トークンを更新した場合は、先に Premiere 接続（premiere-relay プロセス）を再起動してください。
            3. ターミナルを使わずに再設定する場合は、先に ApertureCut を終了してから「ApertureCut MCP Setup」を開いてください。

            リモート接続（任意）:
            • OpenAI Secure MCP Tunnel（ワークスペースの Tunnel ID と Runtime API Key）を使用します。
            • この設定を保存しても ChatGPT への自動登録やトンネル疎通の事前保証は行われません。ChatGPT 側でカスタムコネクタを手動選択してください。
            """
        case .it:
            return """
            Connessione MCP locale (Codex / client MCP via STDIO)
            • Nome server: Premiere
            • Trasporto: STDIO
            • Comando (percorso assoluto): \(relayPath)
            • Argomenti (args): (vuoto)
            • Variabili d'ambiente (env): (vuoto)
            • Directory di lavoro (cwd): (vuoto)

            Comando rapido per Codex CLI:
              codex mcp add Premiere -- \(quoted)

            Ordine di utilizzo:
            1. Apri prima ApertureCut (MCP è attivo solo mentre l'editor è aperto).
            2. Collega il client MCP e aggiorna gli strumenti (refresh tools). Dopo la rotazione del token, riavvia prima la connessione Premiere (processo premiere-relay).
            3. Per riconfigurare senza Terminale, chiudi prima ApertureCut e apri «ApertureCut MCP Setup».

            Connessione remota (opzionale):
            • Usa OpenAI Secure MCP Tunnel con Tunnel ID e Runtime API Key del tuo workspace.
            • Il salvataggio non registra automaticamente il connettore in ChatGPT né certifica la connessione del tunnel; seleziona manualmente il connettore personalizzato in ChatGPT.
            """
        case .en:
            return """
            Local MCP connection (Codex / STDIO MCP clients)
            • Server name: Premiere
            • Transport: STDIO
            • Command (absolute path): \(relayPath)
            • Arguments (args): (empty)
            • Environment (env): (empty)
            • Working directory (cwd): (empty)

            Quick command for Codex CLI:
              codex mcp add Premiere -- \(quoted)

            Usage order:
            1. Open ApertureCut first (MCP listens only while the editor window is open).
            2. Connect the MCP client and refresh tools. After token rotation, restart the Premiere connection (premiere-relay process) first.
            3. To reconfigure later without Terminal, quit ApertureCut first and open "ApertureCut MCP Setup".

            Remote connection (optional):
            • Uses OpenAI Secure MCP Tunnel with your workspace Tunnel ID and Runtime API Key.
            • Saving settings does not auto-register connectors in ChatGPT and does not pre-validate tunnel connectivity; select your custom connector manually in ChatGPT.
            """
        }
    }
}

func shellQuote(_ s: String) -> String {
    if !s.isEmpty && s.unicodeScalars.allSatisfy({ CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "/._-")).contains($0) }) {
        return s
    }
    return "'" + s.replacingOccurrences(of: "'", with: "'\\''") + "'"
}

func isValidHexToken(_ s: String) -> Bool {
    guard s.utf8.count == 64 else { return false }
    return s.utf8.allSatisfy { b in
        (b >= 48 && b <= 57) || (b >= 65 && b <= 70) || (b >= 97 && b <= 102)
    }
}

func randomHex(_ byteCount: Int) throws -> String {
    var data = [UInt8](repeating: 0, count: byteCount)
    guard SecRandomCopyBytes(kSecRandomDefault, data.count, &data) == errSecSuccess else {
        throw ConfigError.random
    }
    return data.map { String(format: "%02x", $0) }.joined()
}

func token() throws -> String {
    try randomHex(32)
}

func canonicalRoot(_ path: String) throws -> String {
    guard path.hasPrefix("/"), !path.contains("\0"),
          let ptr = path.withCString({ Darwin.realpath($0, nil) }) else {
        throw ConfigError.invalid(L.pick(
            "Approved folder does not exist or is not an absolute path: \(path)",
            es: "La carpeta aprobada no existe o no es una ruta absoluta: \(path)",
            ja: "承認フォルダが存在しないか絶対パスではありません: \(path)",
            it: "La cartella approvata non esiste o non è un percorso assoluto: \(path)"
        ))
    }
    defer { Darwin.free(ptr) }
    return String(cString: ptr)
}

func coherentHome() throws -> String {
    guard let home = ProcessInfo.processInfo.environment["HOME"],
          !home.isEmpty, home.hasPrefix("/"), home != "/", !home.contains("\0") else {
        throw ConfigError.invalid(L.pick(
            "HOME environment variable is missing or invalid.",
            es: "La variable de entorno HOME falta o no es válida.",
            ja: "環境変数 HOME が未設定または無効です。",
            it: "La variabile d'ambiente HOME manca o non è valida."
        ))
    }
    var st = Darwin.stat()
    guard Darwin.lstat(home, &st) == 0,
          (st.st_mode & S_IFMT) == S_IFDIR,
          st.st_uid == Darwin.geteuid() else {
        throw ConfigError.unsafeFile(L.pick(
            "HOME directory must be a real directory owned by the current user.",
            es: "El directorio HOME debe ser una carpeta real propiedad del usuario actual.",
            ja: "HOME ディレクトリは現在のユーザーが所有する実ディレクトリである必要があります。",
            it: "La directory HOME deve essere una cartella reale di proprietà dell'utente corrente."
        ))
    }
    return home.hasSuffix("/") ? String(home.dropLast()) : home
}

func supportDirPath() throws -> String {
    try coherentHome() + "/Library/Application Support/ApertureCut"
}

func settingsFilePath() throws -> String {
    try supportDirPath() + "/mcp-settings.json"
}

func editorLockPath() throws -> String {
    try supportDirPath() + "/editor.lock"
}

func realRelayPath() -> String {
    let arg0 = CommandLine.arguments.first ?? ""
    let exeURL = URL(fileURLWithPath: arg0).standardizedFileURL
    let binDir = exeURL.deletingLastPathComponent()
    let candidate = binDir.appendingPathComponent("premiere-relay").path
    if let resolved = try? canonicalRoot(candidate) {
        return resolved
    }
    if let resolvedDir = try? canonicalRoot(binDir.path) {
        return resolvedDir + "/premiere-relay"
    }
    return candidate
}

// The editor passes its already-locked open file description on stdin.
func verifyEditorLease() throws {
    let path = try editorLockPath()
    var held = Darwin.stat()
    var named = Darwin.stat()
    guard Darwin.fstat(STDIN_FILENO, &held) == 0,
          Darwin.lstat(path, &named) == 0,
          held.st_dev == named.st_dev,
          held.st_ino == named.st_ino,
          (held.st_mode & S_IFMT) == S_IFREG,
          held.st_uid == Darwin.geteuid(),
          Darwin.flock(STDIN_FILENO, LOCK_EX | LOCK_NB) == 0 else {
        throw ConfigError.leaseRequired(L.pick(
            "Editor configuration lease is missing or busy. Quit ApertureCut and launch configuration through ApertureCut.",
            es: "El bloqueo de configuración del editor falta o está ocupado. Cierra ApertureCut e inicia la configuración desde ApertureCut.",
            ja: "エディタ設定ロックが確認できません。ApertureCut を終了してから設定を開いてください。",
            it: "Il blocco di configurazione dell'editor manca o è occupato. Chiudi ApertureCut e avvia la configurazione tramite ApertureCut."
        ))
    }
}

func ensureOwnedDirectory(_ path: String, createMode: mode_t) throws -> Darwin.stat {
    var st = Darwin.stat()
    if Darwin.lstat(path, &st) != 0 {
        if Darwin.errno == ENOENT {
            guard Darwin.mkdir(path, createMode) == 0 else {
                throw ConfigError.io(L.pick(
                    "Unable to create directory: \(path)",
                    es: "No se pudo crear el directorio: \(path)",
                    ja: "ディレクトリを作成できません: \(path)",
                    it: "Impossibile creare la directory: \(path)"
                ))
            }
            guard Darwin.lstat(path, &st) == 0 else {
                throw ConfigError.io("Unable to inspect created directory.")
            }
        } else {
            throw ConfigError.io("Unable to inspect directory: \(path)")
        }
    }
    guard (st.st_mode & S_IFMT) == S_IFDIR else {
        throw ConfigError.unsafeFile(L.pick(
            "Refusing symbolic link or non-directory in configuration path: \(path)",
            es: "Se rechazó un enlace simbólico o elemento que no es carpeta en la ruta de configuración: \(path)",
            ja: "設定パス内のシンボリックリンクまたは非ディレクトリを拒否しました: \(path)",
            it: "Rifiutato link simbolico o elemento non directory nel percorso di configurazione: \(path)"
        ))
    }
    guard st.st_uid == Darwin.geteuid() else {
        throw ConfigError.unsafeFile(L.pick(
            "Configuration directory is not owned by the current user: \(path)",
            es: "El directorio de configuración no pertenece al usuario actual: \(path)",
            ja: "設定ディレクトリの所有者が現在のユーザーではありません: \(path)",
            it: "La directory di configurazione non appartiene all'utente corrente: \(path)"
        ))
    }
    return st
}

func inspectExistingParentChain(home: String) throws -> Darwin.stat? {
    let uid = Darwin.geteuid()
    for rel in ["/Library", "/Library/Application Support", "/Library/Application Support/ApertureCut"] {
        let p = home + rel
        var st = Darwin.stat()
        if Darwin.lstat(p, &st) != 0 {
            if Darwin.errno == ENOENT { return nil }
            throw ConfigError.io("Cannot inspect \(p)")
        }
        guard (st.st_mode & S_IFMT) == S_IFDIR else {
            throw ConfigError.unsafeFile(L.pick(
                "Configuration directory component is not a real directory (symlinks are rejected): \(p)",
                es: "Un componente de la ruta de configuración no es una carpeta real (se rechazan enlaces simbólicos): \(p)",
                ja: "設定パスの構成要素が実ディレクトリではありません（シンボリックリンク不可）: \(p)",
                it: "Un componente del percorso di configurazione non è una directory reale (link simbolici rifiutati): \(p)"
            ))
        }
        guard st.st_uid == uid else {
            throw ConfigError.unsafeFile("Directory \(p) is not owned by the current user.")
        }
        if rel == "/Library/Application Support/ApertureCut" {
            return st
        }
    }
    return nil
}

func validateLoadedSettings(_ s: Settings) throws {
    guard ["inspect", "project", "full"].contains(s.access) else {
        throw ConfigError.invalid(L.pick(
            "Settings file has an invalid access mode.",
            es: "El archivo de configuración contiene un modo de acceso no válido.",
            ja: "設定ファイルのアクセスモードが無効です。",
            it: "Il file delle impostazioni contiene una modalità di accesso non valida."
        ))
    }
    guard s.localBearer.isEmpty || isValidHexToken(s.localBearer) else {
        throw ConfigError.invalid(L.pick(
            "Settings file has a malformed local token.",
            es: "El archivo de configuración tiene un token local mal formado.",
            ja: "設定ファイルのローカルトークン形式が不正です。",
            it: "Il file delle impostazioni contiene un token locale non valido."
        ))
    }
    if s.localEnabled && !isValidHexToken(s.localBearer) {
        throw ConfigError.invalid(L.pick(
            "Enabled local MCP requires a 64-character hex token.",
            es: "MCP local habilitado requiere un token hexadecimal de 64 caracteres.",
            ja: "ローカル MCP の有効化には 64 文字の 16 進トークンが必要です。",
            it: "MCP locale abilitato richiede un token esadecimale di 64 caratteri."
        ))
    }
    for root in s.approvedRoots {
        guard root.hasPrefix("/"), root != "/", !root.contains("\0") else {
            throw ConfigError.invalid(L.pick(
                "Settings file contains an invalid approved folder path.",
                es: "El archivo de configuración contiene una carpeta aprobada no válida.",
                ja: "設定ファイルに無効な承認フォルダパスが含まれています。",
                it: "Il file delle impostazioni contiene un percorso di cartella approvata non valido."
            ))
        }
    }
    if s.tunnelEnabled {
        let tid = s.tunnelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard s.localEnabled, !tid.isEmpty, !s.runtimeKey.isEmpty else {
            throw ConfigError.invalid(L.pick(
                "Enabled tunnel requires local MCP, Tunnel ID, and Runtime API Key.",
                es: "El túnel habilitado requiere MCP local, Tunnel ID y Runtime API Key.",
                ja: "トンネルを有効にするにはローカル MCP、Tunnel ID、Runtime API Key が必要です。",
                it: "Il tunnel abilitato richiede MCP locale, Tunnel ID e Runtime API Key."
            ))
        }
    }
}

func load() throws -> Settings? {
    let home = try coherentHome()
    guard let dirSt = try inspectExistingParentChain(home: home) else {
        return nil
    }
    let filePath = home + "/Library/Application Support/ApertureCut/mcp-settings.json"
    var lstatBuf = Darwin.stat()
    if Darwin.lstat(filePath, &lstatBuf) != 0 {
        if Darwin.errno == ENOENT { return nil }
        throw ConfigError.io("Cannot inspect mcp-settings.json.")
    }
    guard (dirSt.st_mode & 0o077) == 0 else {
        throw ConfigError.unsafeFile(L.pick(
            "Configuration folder ~/Library/Application Support/ApertureCut must be private (0700).",
            es: "La carpeta ~/Library/Application Support/ApertureCut debe ser privada (permisos 0700).",
            ja: "設定フォルダ ~/Library/Application Support/ApertureCut はプライベート権限 (0700) である必要があります。",
            it: "La cartella ~/Library/Application Support/ApertureCut deve essere privata (permessi 0700)."
        ))
    }
    let uid = Darwin.geteuid()
    guard (lstatBuf.st_mode & S_IFMT) == S_IFREG else {
        throw ConfigError.unsafeFile(L.pick(
            "mcp-settings.json must be a regular file (symlinks and special files are rejected).",
            es: "mcp-settings.json debe ser un archivo regular (se rechazan enlaces simbólicos y archivos especiales).",
            ja: "mcp-settings.json は通常ファイルである必要があります（シンボリックリンク等は不可）。",
            it: "mcp-settings.json deve essere un file regolare (link simbolici e file speciali rifiutati)."
        ))
    }
    guard lstatBuf.st_uid == uid else {
        throw ConfigError.unsafeFile(L.pick(
            "mcp-settings.json is not owned by the current user.",
            es: "mcp-settings.json no pertenece al usuario actual.",
            ja: "mcp-settings.json の所有者が現在のユーザーではありません。",
            it: "mcp-settings.json non appartiene all'utente corrente."
        ))
    }
    guard lstatBuf.st_nlink == 1 else {
        throw ConfigError.unsafeFile(L.pick(
            "mcp-settings.json must not have hard links.",
            es: "mcp-settings.json no debe tener enlaces duros (hard links).",
            ja: "mcp-settings.json にハードリンクを設定することはできません。",
            it: "mcp-settings.json non deve avere hard link."
        ))
    }
    guard (lstatBuf.st_mode & 0o777) == 0o600 else {
        throw ConfigError.unsafeFile(L.pick(
            "mcp-settings.json must have 0600 permissions.",
            es: "mcp-settings.json debe tener permisos 0600.",
            ja: "mcp-settings.json の権限は 0600 である必要があります。",
            it: "mcp-settings.json deve avere permessi 0600."
        ))
    }
    guard lstatBuf.st_size > 0 && lstatBuf.st_size <= off_t(maxSettingsBytes) else {
        throw ConfigError.invalid(L.pick(
            "mcp-settings.json is empty or exceeds the 64 KiB limit.",
            es: "mcp-settings.json está vacío o supera el límite de 64 KiB.",
            ja: "mcp-settings.json が空であるか 64 KiB の上限を超えています。",
            it: "mcp-settings.json è vuoto o supera il limite di 64 KiB."
        ))
    }
    let fd = Darwin.open(filePath, O_RDONLY | O_NOFOLLOW | O_CLOEXEC)
    guard fd >= 0 else {
        throw ConfigError.unsafeFile("Unable to safely open mcp-settings.json.")
    }
    defer { _ = Darwin.close(fd) }

    var fstatBuf = Darwin.stat()
    guard Darwin.fstat(fd, &fstatBuf) == 0,
          fstatBuf.st_dev == lstatBuf.st_dev,
          fstatBuf.st_ino == lstatBuf.st_ino,
          (fstatBuf.st_mode & S_IFMT) == S_IFREG,
          fstatBuf.st_uid == uid,
          fstatBuf.st_nlink == 1,
          (fstatBuf.st_mode & 0o777) == 0o600 else {
        throw ConfigError.unsafeFile("mcp-settings.json changed during verification.")
    }

    var data = Data()
    var buffer = [UInt8](repeating: 0, count: 4096)
    while true {
        let n = buffer.withUnsafeMutableBytes { rawBuf -> Int in
            guard let base = rawBuf.baseAddress else { return 0 }
            return Darwin.read(fd, base, rawBuf.count)
        }
        if n < 0 {
            if Darwin.errno == EINTR { continue }
            throw ConfigError.io("Error reading mcp-settings.json.")
        }
        if n == 0 { break }
        data.append(buffer, count: n)
        if data.count > maxSettingsBytes {
            throw ConfigError.invalid("mcp-settings.json exceeds 64 KiB.")
        }
    }

    let decoded: Settings
    do {
        decoded = try JSONDecoder().decode(Settings.self, from: data)
    } catch {
        throw ConfigError.invalid(L.pick(
            "mcp-settings.json is not valid JSON for ApertureCut MCP settings.",
            es: "mcp-settings.json no contiene un JSON válido de configuración MCP.",
            ja: "mcp-settings.json の JSON 形式が無効です。",
            it: "mcp-settings.json non contiene un JSON valido per le impostazioni MCP."
        ))
    }
    try validateLoadedSettings(decoded)
    return decoded
}

// Every write path (interactive UI and automated tests) requires the active editor lease.
func save(_ s: Settings) throws {
    try verifyEditorLease()
    try validateLoadedSettings(s)

    let home = try coherentHome()
    _ = try ensureOwnedDirectory(home + "/Library", createMode: mode_t(0o700))
    _ = try ensureOwnedDirectory(home + "/Library/Application Support", createMode: mode_t(0o700))
    let dirPath = home + "/Library/Application Support/ApertureCut"
    _ = try ensureOwnedDirectory(dirPath, createMode: mode_t(0o700))

    let dirFd = Darwin.open(dirPath, O_RDONLY | O_NOFOLLOW | O_DIRECTORY | O_CLOEXEC)
    guard dirFd >= 0 else {
        throw ConfigError.unsafeFile("Cannot open private configuration directory.")
    }
    defer { _ = Darwin.close(dirFd) }

    let uid = Darwin.geteuid()
    var dirSt = Darwin.stat()
    guard Darwin.fstat(dirFd, &dirSt) == 0,
          (dirSt.st_mode & S_IFMT) == S_IFDIR,
          dirSt.st_uid == uid else {
        throw ConfigError.unsafeFile("Configuration directory failed ownership or type check.")
    }
    if (dirSt.st_mode & 0o777) != 0o700 {
        guard Darwin.fchmod(dirFd, mode_t(0o700)) == 0,
              Darwin.fstat(dirFd, &dirSt) == 0,
              (dirSt.st_mode & 0o777) == 0o700 else {
            throw ConfigError.unsafeFile("Unable to set 0700 permissions on configuration directory.")
        }
    }

    let targetPath = dirPath + "/mcp-settings.json"
    var existing = Darwin.stat()
    if Darwin.lstat(targetPath, &existing) == 0 {
        guard (existing.st_mode & S_IFMT) == S_IFREG,
              existing.st_uid == uid,
              existing.st_nlink == 1 else {
            throw ConfigError.unsafeFile(L.pick(
                "Refusing to overwrite unsafe mcp-settings.json (symlink, hardlink, non-regular file, or wrong owner).",
                es: "Se rechazó sobrescribir mcp-settings.json inseguro (enlace simbólico, enlace duro, archivo especial o propietario distinto).",
                ja: "安全でない mcp-settings.json（シンボリックリンク・ハードリンク・非通常ファイル・所有者不一致）の上書きを拒否しました。",
                it: "Rifiutata sovrascrittura di mcp-settings.json non sicuro (link simbolico, hard link, file speciale o proprietario diverso)."
            ))
        }
    } else if Darwin.errno != ENOENT {
        throw ConfigError.io("Cannot inspect destination mcp-settings.json.")
    }

    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
    var payload = try encoder.encode(s)
    payload.append(0x0A)
    // Enforce the reader's limit on the actual serialized bytes, including the final LF.
    guard payload.count <= maxSettingsBytes else {
        throw ConfigError.invalid(L.pick(
            "Settings exceed 64 KiB. Shorten the folder list or check the tunnel fields.",
            es: "La configuración supera 64 KiB. Reduce la lista de carpetas o revisa los campos del túnel.",
            ja: "設定が 64 KiB を超えています。フォルダ数を減らすか、トンネルの入力欄を確認してください。",
            it: "Le impostazioni superano 64 KiB. Riduci le cartelle o verifica i campi del tunnel."
        ))
    }

    let nonce = try randomHex(16)
    let tmpPath = dirPath + "/.mcp-settings.json.tmp." + nonce
    var fd = Darwin.open(tmpPath, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, mode_t(0o600))
    guard fd >= 0 else {
        throw ConfigError.io("Unable to create private temporary settings file.")
    }
    var cleanupTmp = true
    defer {
        if fd >= 0 { _ = Darwin.close(fd) }
        if cleanupTmp { _ = Darwin.unlink(tmpPath) }
    }

    var tmpSt = Darwin.stat()
    guard Darwin.fstat(fd, &tmpSt) == 0,
          (tmpSt.st_mode & S_IFMT) == S_IFREG,
          tmpSt.st_uid == uid,
          tmpSt.st_nlink == 1,
          Darwin.fchmod(fd, mode_t(0o600)) == 0 else {
        throw ConfigError.unsafeFile("Temporary settings file failed security checks.")
    }

    try payload.withUnsafeBytes { rawBuf in
        guard let base = rawBuf.baseAddress else { return }
        var written = 0
        while written < rawBuf.count {
            let n = Darwin.write(fd, base.advanced(by: written), rawBuf.count - written)
            if n < 0 {
                if Darwin.errno == EINTR { continue }
                throw ConfigError.io("Failed writing temporary settings file.")
            }
            if n == 0 {
                throw ConfigError.io("Unexpected short write on temporary settings file.")
            }
            written += n
        }
    }

    guard Darwin.fsync(fd) == 0 else {
        throw ConfigError.io("Failed syncing temporary settings file.")
    }
    guard Darwin.close(fd) == 0 else {
        fd = -1
        throw ConfigError.io("Failed closing temporary settings file.")
    }
    fd = -1

    var tmpVerify = Darwin.stat()
    guard Darwin.lstat(tmpPath, &tmpVerify) == 0,
          tmpVerify.st_dev == tmpSt.st_dev,
          tmpVerify.st_ino == tmpSt.st_ino,
          (tmpVerify.st_mode & S_IFMT) == S_IFREG,
          tmpVerify.st_uid == uid,
          tmpVerify.st_nlink == 1,
          (tmpVerify.st_mode & 0o777) == 0o600 else {
        throw ConfigError.unsafeFile("Temporary settings file changed before atomic rename.")
    }

    guard Darwin.rename(tmpPath, targetPath) == 0 else {
        throw ConfigError.io("Atomic rename of mcp-settings.json failed.")
    }
    cleanupTmp = false
    _ = Darwin.fsync(dirFd)
}

func prepareSettings(
    previous: Settings,
    localEnabled: Bool,
    access: String,
    rawRoots: [String],
    tunnelEnabled: Bool,
    rawTunnelId: String,
    enteredRuntimeKey: String,
    rotateToken: Bool
) throws -> Settings {
    guard ["inspect", "project", "full"].contains(access) else {
        throw ConfigError.invalid("Invalid access mode.")
    }
    var resolvedRoots: [String] = []
    for raw in rawRoots {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { continue }
        var isDir: ObjCBool = false
        guard trimmed.hasPrefix("/"), trimmed != "/",
              FileManager.default.fileExists(atPath: trimmed, isDirectory: &isDir),
              isDir.boolValue else {
            throw ConfigError.invalid(L.pick(
                "Folder must be an existing absolute directory (not /): \(trimmed)",
                es: "La carpeta debe ser un directorio absoluto existente (distinto de /): \(trimmed)",
                ja: "フォルダは実在する絶対パスのディレクトリ（/ 以外）を指定してください: \(trimmed)",
                it: "La cartella deve essere una directory assoluta esistente (diversa da /): \(trimmed)"
            ))
        }
        let resolved = try canonicalRoot(trimmed)
        // An unavailable saved root must not be silently rebound to a new location on Save.
        guard resolved != "/",
              (!previous.approvedRoots.contains(trimmed) || resolved == trimmed),
              FileManager.default.fileExists(atPath: resolved, isDirectory: &isDir),
              isDir.boolValue else {
            throw ConfigError.invalid(L.pick(
                "Resolved folder is not a valid specific directory: \(resolved)",
                es: "La carpeta resuelta no es un directorio específico válido: \(resolved)",
                ja: "解決後のパスが有効なディレクトリではありません: \(resolved)",
                it: "La cartella risolta non è una directory specifica valida: \(resolved)"
            ))
        }
        if !resolvedRoots.contains(resolved) {
            resolvedRoots.append(resolved)
        }
    }

    let effectiveTunnel = localEnabled && tunnelEnabled
    let cleanTunnelId = rawTunnelId.trimmingCharacters(in: .whitespacesAndNewlines)

    // Retain existing runtime key ONLY if the Tunnel ID is non-empty and unchanged.
    var effectiveKey = (!cleanTunnelId.isEmpty && cleanTunnelId == previous.tunnelId) ? previous.runtimeKey : ""
    if !enteredRuntimeKey.isEmpty {
        effectiveKey = enteredRuntimeKey
    }
    if cleanTunnelId.isEmpty {
        effectiveKey = ""
    }

    if effectiveTunnel && (cleanTunnelId.isEmpty || effectiveKey.isEmpty) {
        throw ConfigError.invalid(L.pick(
            "OpenAI Secure MCP Tunnel requires both Tunnel ID and Runtime API Key.",
            es: "OpenAI Secure MCP Tunnel requiere tanto el Tunnel ID como la Runtime API Key.",
            ja: "OpenAI Secure MCP Tunnel を有効にするには Tunnel ID と Runtime API Key の両方が必要です。",
            it: "OpenAI Secure MCP Tunnel richiede sia il Tunnel ID sia la Runtime API Key."
        ))
    }

    var bearer = previous.localBearer
    let scopeChanged =
        localEnabled != previous.localEnabled ||
        access != previous.access ||
        resolvedRoots != previous.approvedRoots ||
        effectiveTunnel != previous.tunnelEnabled ||
        cleanTunnelId != previous.tunnelId ||
        !enteredRuntimeKey.isEmpty
    if !isValidHexToken(bearer) || rotateToken || scopeChanged {
        bearer = try token()
    }

    return Settings(
        localEnabled: localEnabled,
        access: access,
        approvedRoots: resolvedRoots,
        tunnelEnabled: effectiveTunnel,
        tunnelId: cleanTunnelId,
        runtimeKey: effectiveKey,
        localBearer: bearer
    )
}

func alert(_ title: String, _ body: String) {
    let a = NSAlert()
    a.messageText = title
    a.informativeText = body
    a.runModal()
}

func chatGPTStatus() -> String {
    let id = "com.openai.chat"
    if !NSRunningApplication.runningApplications(withBundleIdentifier: id).isEmpty { return "running" }
    return NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) == nil ? "not detected" : "installed"
}

// Copyable connection instructions dialog; never displays or copies tokens or API keys.
func showInstructionsDialog(title: String, relayPath: String) {
    let text = L.instructionsText(relayPath: relayPath)
    let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 540, height: 260))
    scroll.hasVerticalScroller = true
    scroll.borderType = .bezelBorder

    let view = NSTextView(frame: NSRect(x: 0, y: 0, width: 520, height: 260))
    view.isEditable = false
    view.isSelectable = true
    view.font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
    view.textContainerInset = NSSize(width: 8, height: 8)
    view.string = text
    scroll.documentView = view

    while true {
        let a = NSAlert()
        a.messageText = title
        a.informativeText = ""
        a.accessoryView = scroll
        a.addButton(withTitle: L.doneButton)
        a.addButton(withTitle: L.copyInstructionsButton)
        let resp = a.runModal()
        if resp == .alertSecondButtonReturn {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
            continue
        }
        break
    }
}

func loadExistingForInteractiveSetup() throws -> Settings {
    while true {
        do {
            return try load() ?? Settings()
        } catch let err as ConfigError {
            let a = NSAlert()
            a.alertStyle = .warning
            a.messageText = L.existingConfigErrorTitle
            a.informativeText = err.userMessage
            a.addButton(withTitle: L.retryButton)
            // Allow clean reset only if the path is not an unsafe symlink/hardlink/foreign file,
            // or if removing a corrupt owned regular file is safe.
            var canReset = false
            if let path = try? settingsFilePath() {
                var st = Darwin.stat()
                if Darwin.lstat(path, &st) == 0,
                   (st.st_mode & S_IFMT) == S_IFREG,
                   st.st_uid == Darwin.geteuid(),
                   st.st_nlink == 1 {
                    canReset = true
                }
            }
            if canReset {
                a.addButton(withTitle: L.resetReconfigureButton)
            }
            a.addButton(withTitle: L.cancelButton)
            let resp = a.runModal()
            if resp == .alertFirstButtonReturn {
                continue
            }
            if canReset && resp == .alertSecondButtonReturn {
                return Settings()
            }
            throw ConfigError.cancelled
        }
    }
}

// Keep the saved fields readable for repair, but fail closed before starting the gateway.
func validateLaunchFolders(_ s: Settings) throws {
    guard s.localEnabled else { return }
    for folder in s.approvedRoots {
        var directory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: folder, isDirectory: &directory),
              directory.boolValue, (try? canonicalRoot(folder)) == folder else {
            throw ConfigError.invalid(L.pick(
                "An approved folder moved or is unavailable. Reconnect the drive, or remove and reselect that folder.",
                es: "Una carpeta aprobada se movió o no está disponible. Reconecta el disco o quítala de la lista y vuelve a seleccionarla.",
                ja: "承認済みのフォルダが移動したか、利用できません。ドライブを接続するか、一覧から削除して再選択してください。",
                it: "Una cartella approvata è stata spostata o non è disponibile. Ricollega il disco o rimuovila e selezionala di nuovo."
            ))
        }
    }
}

func configure() throws {
    try verifyEditorLease()
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.activate(ignoringOtherApps: true)

    let previous = try loadExistingForInteractiveSetup()
    do {
        try validateLaunchFolders(previous)
    } catch let err as ConfigError {
        alert(L.invalidConfigTitle, err.userMessage)
    }
    var draftLocal = previous.localEnabled
    var draftAccessIndex = ["inspect", "project", "full"].firstIndex(of: previous.access) ?? 0
    var draftFolders = previous.approvedRoots.joined(separator: "\n")
    var draftRotate = false
    var draftTunnel = previous.tunnelEnabled
    var draftTunnelId = previous.tunnelId
    // Only the unsaved user input lives in this dialog. Never preload the key on disk.
    var draftKey = ""
    let relayPath = realRelayPath()

    while true {
        let local = NSButton(checkboxWithTitle: L.enableLocal, target: nil, action: nil)
        local.state = draftLocal ? .on : .off

        let access = NSPopUpButton(frame: .zero, pullsDown: false)
        access.addItems(withTitles: L.accessChoices)
        access.selectItem(at: draftAccessIndex)

        let folders = NSTextField(string: draftFolders)
        folders.placeholderString = L.foldersPlaceholder
        folders.lineBreakMode = .byWordWrapping
        folders.maximumNumberOfLines = 4

        let rotate = NSButton(checkboxWithTitle: L.rotateToken, target: nil, action: nil)
        rotate.state = draftRotate ? .on : .off

        let remote = NSButton(checkboxWithTitle: L.enableTunnel, target: nil, action: nil)
        remote.state = draftTunnel ? .on : .off

        let tunnel = NSTextField(string: draftTunnelId)
        tunnel.placeholderString = L.tunnelIdPlaceholder

        let key = NSSecureTextField(string: draftKey)
        let hasSavedKeyForCurrentId = !previous.runtimeKey.isEmpty && !previous.tunnelId.isEmpty && draftTunnelId.trimmingCharacters(in: .whitespacesAndNewlines) == previous.tunnelId
        key.placeholderString = hasSavedKeyForCurrentId ? L.runtimeKeyRetainPlaceholder : L.runtimeKeyEmptyPlaceholder

        let chatLabel = NSTextField(wrappingLabelWithString: L.chatGPTDesktopLabel(chatGPTStatus()))
        chatLabel.textColor = .secondaryLabelColor

        let stack = NSStackView(views: [
            local,
            NSTextField(labelWithString: L.accessLabel),
            access,
            NSTextField(labelWithString: L.foldersLabel),
            folders,
            rotate,
            remote,
            tunnel,
            key,
            chatLabel
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.frame = NSRect(x: 0, y: 0, width: 480, height: 350)
        for f in [access, folders, tunnel, key, chatLabel] {
            f.widthAnchor.constraint(equalToConstant: 470).isActive = true
        }

        let a = NSAlert()
        a.messageText = L.windowTitle
        a.informativeText = L.windowIntro
        a.accessoryView = stack
        a.addButton(withTitle: L.saveButton)
        a.addButton(withTitle: L.cancelButton)
        a.addButton(withTitle: L.chooseFolderButton)
        a.addButton(withTitle: L.viewInstructionsButton)

        let response = a.runModal()
        draftLocal = (local.state == .on)
        draftAccessIndex = max(0, min(2, access.indexOfSelectedItem))
        draftFolders = folders.stringValue
        draftRotate = (rotate.state == .on)
        draftTunnel = (remote.state == .on)
        let newTunnelID = tunnel.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let changedID = draftTunnelId.trimmingCharacters(in: .whitespacesAndNewlines) != newTunnelID
        // An untouched draft must not follow a change of tunnel.
        draftKey = (changedID && key.stringValue == draftKey) ? "" : key.stringValue
        draftTunnelId = tunnel.stringValue

        if response == .alertThirdButtonReturn {
            let panel = NSOpenPanel()
            panel.canChooseDirectories = true
            panel.canChooseFiles = false
            panel.allowsMultipleSelection = true
            if panel.runModal() == .OK {
                let existing = draftFolders.split(separator: "\n").map(String.init).filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
                draftFolders = (existing + panel.urls.map { $0.path }).joined(separator: "\n")
            }
            continue
        }
        if response.rawValue == NSApplication.ModalResponse.alertThirdButtonReturn.rawValue + 1 {
            showInstructionsDialog(title: L.windowTitle, relayPath: relayPath)
            continue
        }
        guard response == .alertFirstButtonReturn else {
            throw ConfigError.cancelled
        }

        let selectedAccess = ["inspect", "project", "full"][draftAccessIndex]
        let rawRoots = draftFolders.split(separator: "\n").map(String.init)

        let prepared: Settings
        do {
            prepared = try prepareSettings(
                previous: previous,
                localEnabled: draftLocal,
                access: selectedAccess,
                rawRoots: rawRoots,
                tunnelEnabled: draftTunnel,
                rawTunnelId: draftTunnelId,
                enteredRuntimeKey: draftKey,
                rotateToken: draftRotate
            )
        } catch let err as ConfigError {
            alert(L.invalidConfigTitle, err.userMessage)
            continue
        }

        if prepared.localEnabled && (prepared.access == "full" || prepared.tunnelEnabled) {
            let c = NSAlert()
            c.alertStyle = .warning
            c.messageText = L.confirmTitle
            if prepared.access == "full" && prepared.tunnelEnabled {
                c.informativeText = L.confirmFullBody + "\n\n" + L.confirmTunnelBody
            } else {
                c.informativeText = prepared.access == "full" ? L.confirmFullBody : L.confirmTunnelBody
            }
            c.addButton(withTitle: L.enableButton)
            c.addButton(withTitle: L.backButton)
            if c.runModal() != .alertFirstButtonReturn {
                continue
            }
        }

        do {
            try save(prepared)
        } catch let err as ConfigError {
            alert(L.invalidConfigTitle, err.userMessage)
            continue
        }

        showInstructionsDialog(title: L.savedTitle, relayPath: relayPath)
        return
    }
}

#if APERTURE_CONFIG_TESTS
func applySettingsFile(_ inputPath: String) throws {
    try verifyEditorLease()
    let previous = try load() ?? Settings()
    let raw = try Data(contentsOf: URL(fileURLWithPath: inputPath))
    let req: TestApplyInput
    do {
        req = try JSONDecoder().decode(TestApplyInput.self, from: raw)
    } catch {
        throw ConfigError.invalid("Invalid settings request JSON.")
    }
    let prepared = try prepareSettings(
        previous: previous,
        localEnabled: req.localEnabled,
        access: req.access,
        rawRoots: req.approvedRoots,
        tunnelEnabled: req.tunnelEnabled,
        rawTunnelId: req.tunnelId,
        enteredRuntimeKey: req.runtimeKey,
        rotateToken: req.rotateToken ?? false
    )
    try save(prepared)
}
#endif

func writeJSON<T: Encodable>(_ value: T) throws {
    let data = try JSONEncoder().encode(value)
    FileHandle.standardOutput.write(data)
}

// Persist only bounded, non-secret status under the coherent HOME directory.
func tunnelStatus(_ state: String) {
    guard let home = try? coherentHome() else { return }
    let dir = URL(fileURLWithPath: home).appendingPathComponent("Library/Application Support/ApertureCut/editor/Logs")
    do {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        let target = dir.appendingPathComponent("tunnel-status.txt")
        try Data((ISO8601DateFormatter().string(from: Date()) + " " + state + "\n").utf8).write(to: target, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: target.path)
    } catch {
        fputs("Unable to record tunnel status.\n", stderr)
    }
}

func probeReady(_ file: URL) -> Bool {
    guard let raw = try? String(contentsOf: file, encoding: .utf8),
          var u = URLComponents(string: raw.trimmingCharacters(in: .whitespacesAndNewlines)),
          u.scheme == "http", u.host == "127.0.0.1",
          let port = u.port, (1...65535).contains(port),
          u.user == nil, u.password == nil else { return false }
    u.path = "/readyz"; u.query = nil; u.fragment = nil
    guard let url = u.url else { return false }
    let probe = Process()
    probe.executableURL = URL(fileURLWithPath: "/usr/bin/curl")
    probe.arguments = ["--disable", "--silent", "--fail", "--noproxy", "*", "--proto", "=http", "--max-time", "2", "--output", "/dev/null", "--write-out", "%{http_code}", url.absoluteString]
    let status = Pipe()
    probe.standardInput = FileHandle.nullDevice
    probe.standardOutput = status
    probe.standardError = FileHandle.nullDevice
    do {
        try probe.run()
        probe.waitUntilExit()
        return probe.terminationStatus == 0 && status.fileHandleForReading.readDataToEndOfFile() == Data("200".utf8)
    } catch {
        return false
    }
}

func supervise() throws {
    guard let s = try load(), s.localEnabled, s.tunnelEnabled,
          !s.tunnelId.isEmpty, !s.runtimeKey.isEmpty, isValidHexToken(s.localBearer) else {
        throw ConfigError.invalid("Tunnel is not enabled or credentials are incomplete.")
    }
    let executable = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
    let companion = executable.appendingPathComponent("cloudflared")
    guard FileManager.default.isExecutableFile(atPath: companion.path) else {
        tunnelStatus("bundled companion missing")
        throw ConfigError.invalid("Bundled cloudflared companion is missing.")
    }
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("aperture-tunnel-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    defer { try? FileManager.default.removeItem(at: dir) }
    let cfg = dir.appendingPathComponent("config.yaml")
    try Data("{}\n".utf8).write(to: cfg, options: .atomic)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: cfg.path)
    let p = Process()
    p.executableURL = executable.appendingPathComponent("tunnel-client")
    p.arguments = [
        "run", "--config", cfg.path,
        "--control-plane.tunnel-id", s.tunnelId,
        "--cloudflared.managed", "--cloudflared.path", companion.path,
        "--mcp.server-url", "http://127.0.0.1:19790/mcp",
        "--mcp.extra-headers", "Authorization: env:APERTURE_AUTH",
        "--mcp.discovery-extra-headers", "Authorization: env:APERTURE_AUTH",
        "--health.listen-addr", "127.0.0.1:0",
        "--health.url-file", dir.appendingPathComponent("health.url").path
    ]
    var env = ProcessInfo.processInfo.environment.filter { ["HOME", "USER", "PATH", "TMPDIR", "LANG"].contains($0.key) }
    env["PATH"] = executable.path + ":/usr/bin:/bin:/usr/sbin:/sbin"
    env["CONTROL_PLANE_API_KEY"] = s.runtimeKey
    env["APERTURE_AUTH"] = "Bearer " + s.localBearer
    p.environment = env
    p.standardOutput = FileHandle.nullDevice
    p.standardError = FileHandle.nullDevice
    p.standardInput = FileHandle.nullDevice
    tunnelStatus("starting; readiness unconfirmed")
    do { try p.run() } catch { tunnelStatus("launch failed"); throw error }
    let stop = DispatchSemaphore(value: 0)
    DispatchQueue.global().async {
        _ = FileHandle.standardInput.readDataToEndOfFile()
        stop.signal()
    }
    var nextProbe = Date()
    var requestedStop = false
    while p.isRunning {
        if stop.wait(timeout: .now() + 0.5) == .success {
            requestedStop = true
            if p.isRunning { p.terminate() }
            for _ in 0..<20 {
                if !p.isRunning { break }
                Thread.sleep(forTimeInterval: 0.1)
            }
            if p.isRunning { Darwin.kill(p.processIdentifier, SIGKILL) }
            break
        }
        if Date() >= nextProbe {
            let ready = probeReady(dir.appendingPathComponent("health.url"))
            tunnelStatus(ready ? "ready" : "not ready")
            nextProbe = Date().addingTimeInterval(5)
        }
    }
    p.waitUntilExit()
    tunnelStatus(requestedStop ? "stopped" : "unexpected exit code \(p.terminationStatus)")
}

do {
    switch CommandLine.arguments.dropFirst().first ?? "--configure" {
    case "--load":
        guard let s = try load() else { exit(2) }
        try validateLaunchFolders(s)
        try writeJSON(RuntimeSettings(
            localEnabled: s.localEnabled,
            access: s.access,
            approvedRoots: s.approvedRoots,
            tunnelEnabled: s.tunnelEnabled,
            localBearer: s.localBearer
        ))
    case "--local-token":
        guard let s = try load() else { exit(2) }
        guard s.localEnabled, isValidHexToken(s.localBearer) else { exit(2) }
        print(s.localBearer)
    case "--detect-clients":
        print(chatGPTStatus())
    case "--canonical-root":
        guard CommandLine.arguments.count == 3 else { exit(64) }
        print(try canonicalRoot(CommandLine.arguments[2]))
    case "--busy":
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        app.activate(ignoringOtherApps: true)
        alert(L.busyTitle, L.busyBody)
    case "--tunnel-supervise":
        try supervise()
    case "--configure":
        let editor = URL(fileURLWithPath: CommandLine.arguments[0])
            .deletingLastPathComponent()
            .appendingPathComponent("ApertureCut")
        let process = Process()
        process.executableURL = editor
        process.arguments = ["--configure-mcp"]
        try process.run()
        process.waitUntilExit()
        exit(process.terminationStatus)
    case "--configure-locked":
        try configure()
    case "--check-config-lease":
        try verifyEditorLease()
    case "--check-ready":
        guard CommandLine.arguments.count == 3 else { exit(64) }
        exit(probeReady(URL(fileURLWithPath: CommandLine.arguments[2])) ? 0 : 1)
    #if APERTURE_CONFIG_TESTS
    case "--apply-settings-file":
        guard CommandLine.arguments.count == 3 else { exit(64) }
        try applySettingsFile(CommandLine.arguments[2])
    #endif
    case "--print-instructions":
        print(L.instructionsText(relayPath: realRelayPath()))
    default:
        exit(64)
    }
} catch let err as ConfigError {
    switch err {
    case .cancelled:
        fputs("ApertureCut MCP configuration cancelled.\n", stderr)
        exit(3)
    default:
        fputs("ApertureCut MCP configuration error: \(err.userMessage)\n", stderr)
        exit(1)
    }
} catch {
    fputs("ApertureCut MCP configuration operation failed.\n", stderr)
    exit(1)
}
