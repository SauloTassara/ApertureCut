import AppKit
import Foundation
import Darwin

// Small companion GUI launcher distributed next to ApertureCut.app so users can
// reopen Premiere MCP Setup from Finder without Terminal while respecting the
// active editor lease (ApertureCut must be closed before reconfiguring).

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

    static var missingTitle: String {
        pick("ApertureCut.app not found",
             es: "No se encontró ApertureCut.app",
             ja: "ApertureCut.app が見つかりません",
             it: "ApertureCut.app non trovato")
    }

    static var missingBody: String {
        pick("Keep \"ApertureCut MCP Setup.app\" in the same folder as \"ApertureCut.app\" (or install \"ApertureCut.app\" in Applications), make sure ApertureCut is closed, and try again.",
             es: "Mantén «ApertureCut MCP Setup.app» en la misma carpeta que «ApertureCut.app» (o instala «ApertureCut.app» en Aplicaciones), asegúrate de que ApertureCut esté cerrado e inténtalo de nuevo.",
             ja: "「ApertureCut MCP Setup.app」を「ApertureCut.app」と同じフォルダに置くか、「ApertureCut.app」をアプリケーションフォルダに配置し、ApertureCut を終了してからもう一度お試しください。",
             it: "Mantieni «ApertureCut MCP Setup.app» nella stessa cartella di «ApertureCut.app» (oppure installa «ApertureCut.app» in Applicazioni), assicurati che ApertureCut sia chiuso e riprova.")
    }

    static var settingsFailedBody: String {
        pick("Could not finish setup. Check that the app is intact and your Application Support folder is writable, then reopen Setup.",
             es: "No se pudo completar la configuración. Revisa que la app esté íntegra y puedas escribir en Application Support. Vuelve a abrir Setup.",
             ja: "設定を完了できませんでした。アプリの状態と Application Support への書き込み権限を確認し、Setup を開き直してください。",
             it: "Configurazione non completata. Verifica che l'app sia integra e che la cartella Application Support sia scrivibile, poi riapri Setup.")
    }

    static var launchFailedTitle: String {
        pick("Unable to open Premiere MCP Setup",
             es: "No se pudo abrir la configuración de Premiere MCP",
             ja: "Premiere MCP 設定を開けませんでした",
             it: "Impossibile aprire la configurazione di Premiere MCP")
    }

    static var launchFailedBody: String {
        pick("ApertureCut could not be started in configuration mode. Verify that ApertureCut.app is intact and not blocked by macOS Gatekeeper.",
             es: "No se pudo iniciar ApertureCut en modo de configuración. Comprueba que ApertureCut.app esté íntegro y no esté bloqueado por Gatekeeper de macOS.",
             ja: "ApertureCut を設定モードで起動できませんでした。ApertureCut.app が破損していないか、macOS Gatekeeper にブロックされていないか確認してください。",
             it: "Impossibile avviare ApertureCut in modalità configurazione. Verifica che ApertureCut.app sia integro e non bloccato da Gatekeeper di macOS.")
    }
}

func showModalError(title: String, body: String) {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.activate(ignoringOtherApps: true)
    let alert = NSAlert()
    alert.alertStyle = .warning
    alert.messageText = title
    alert.informativeText = body
    alert.runModal()
}

func canonicalDirectory(_ path: String) -> String? {
    guard path.hasPrefix("/"), !path.contains("\0"),
          let ptr = path.withCString({ Darwin.realpath($0, nil) }) else {
        return nil
    }
    defer { Darwin.free(ptr) }
    let resolved = String(cString: ptr)
    var st = Darwin.stat()
    guard Darwin.lstat(resolved, &st) == 0, (st.st_mode & S_IFMT) == S_IFDIR else {
        return nil
    }
    return resolved
}

func validateEditorBundle(in parentDir: String) -> String? {
    guard let baseDir = canonicalDirectory(parentDir) else {
        return nil
    }
    let uid = Darwin.geteuid()
    let bundleDir = (baseDir == "/" ? "" : baseDir) + "/ApertureCut.app"
    for dirComponent in [
        bundleDir,
        bundleDir + "/Contents",
        bundleDir + "/Contents/MacOS"
    ] {
        var st = Darwin.stat()
        guard Darwin.lstat(dirComponent, &st) == 0,
              (st.st_mode & S_IFMT) == S_IFDIR,
              (st.st_uid == uid || st.st_uid == 0) else {
            return nil
        }
    }
    let execPath = bundleDir + "/Contents/MacOS/ApertureCut"
    var execSt = Darwin.stat()
    guard Darwin.lstat(execPath, &execSt) == 0,
          (execSt.st_mode & S_IFMT) == S_IFREG,
          (execSt.st_uid == uid || execSt.st_uid == 0),
          execSt.st_nlink == 1,
          Darwin.access(execPath, X_OK) == 0 else {
        return nil
    }
    return execPath
}

func candidateParentDirectories() -> [String] {
    var dirs: [String] = []
    let rawExe = Bundle.main.executablePath ?? CommandLine.arguments.first ?? ""
    if !rawExe.isEmpty {
        let exeDir = URL(fileURLWithPath: rawExe).deletingLastPathComponent().path
        if let realExeDir = canonicalDirectory(exeDir) {
            // .../ApertureCut MCP Setup.app/Contents/MacOS -> sibling parent folder
            let siblingParent = URL(fileURLWithPath: realExeDir)
                .deletingLastPathComponent()
                .deletingLastPathComponent()
                .deletingLastPathComponent()
                .path
            if !siblingParent.isEmpty {
                dirs.append(siblingParent)
            }
        }
    }
    dirs.append("/Applications")
    if let home = ProcessInfo.processInfo.environment["HOME"],
       home.hasPrefix("/"), home != "/", !home.contains("\0") {
        let trimmed = home.hasSuffix("/") ? String(home.dropLast()) : home
        dirs.append(trimmed + "/Applications")
    }
    return dirs
}

func locateEditor() -> String? {
    var seen = Set<String>()
    for dir in candidateParentDirectories() {
        if seen.insert(dir).inserted, let found = validateEditorBundle(in: dir) {
            return found
        }
    }
    return nil
}

let args = Array(CommandLine.arguments.dropFirst()).filter { !$0.hasPrefix("-psn_") }

if args.count == 2 && args[0] == "--locate-editor" {
    guard let execPath = validateEditorBundle(in: args[1]) else {
        fputs("ApertureCut.app executable not found or failed ownership/symlink validation.\n", stderr)
        exit(1)
    }
    print(execPath)
    exit(0)
}

guard args.isEmpty else {
    fputs("Usage: aperture-mcp-setup [--locate-editor <directory>]\n", stderr)
    exit(64)
}

guard let editorExecutable = locateEditor() else {
    showModalError(title: L.missingTitle, body: L.missingBody)
    exit(1)
}

let process = Process()
process.executableURL = URL(fileURLWithPath: editorExecutable)
process.arguments = ["--configure-mcp"]
do {
    try process.run()
    process.waitUntilExit()
    // Cancelled (3) and busy (4) were already handled in the native setup UI.
    if process.terminationReason == .exit && [Int32(0), 3, 4].contains(process.terminationStatus) {
        exit(process.terminationStatus)
    }
    showModalError(title: L.launchFailedTitle, body: L.settingsFailedBody)
    exit(1)
} catch {
    showModalError(title: L.launchFailedTitle, body: L.launchFailedBody)
    exit(1)
}
