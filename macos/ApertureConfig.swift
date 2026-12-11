import AppKit
import Foundation
import Security
import Darwin

// Private configuration belongs to the current macOS user, not the editor project.
struct Settings: Codable {
    var localEnabled = false
    var access = "inspect"
    var approvedRoots: [String] = []
    var tunnelEnabled = false
    var tunnelId = ""
    var runtimeKey = ""
    var localBearer = ""
}
struct RuntimeSettings: Encodable {
    let localEnabled: Bool
    let access: String
    let approvedRoots: [String]
    let tunnelEnabled: Bool
    let localBearer: String
}
enum ConfigError: Error { case keychain(OSStatus), invalid, random }
let service = "local.aperturecut.editor"
let account = "premiere-mcp"
func query() -> [String: Any] {
    [kSecClass as String: kSecClassGenericPassword,
     kSecAttrService as String: service, kSecAttrAccount as String: account]
}
func load() throws -> Settings? {
    var q = query()
    q[kSecReturnData as String] = true
    q[kSecMatchLimit as String] = kSecMatchLimitOne
    var item: CFTypeRef?
    let status = SecItemCopyMatching(q as CFDictionary, &item)
    if status == errSecItemNotFound { return nil }
    guard status == errSecSuccess, let data = item as? Data else { throw ConfigError.keychain(status) }
    return try JSONDecoder().decode(Settings.self, from: data)
}
func save(_ s: Settings) throws {
    let data = try JSONEncoder().encode(s)
    let update = SecItemUpdate(query() as CFDictionary, [kSecValueData as String: data] as CFDictionary)
    if update == errSecItemNotFound {
        var q = query()
        q[kSecValueData as String] = data
        q[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let add = SecItemAdd(q as CFDictionary, nil)
        guard add == errSecSuccess else { throw ConfigError.keychain(add) }
    } else if update != errSecSuccess { throw ConfigError.keychain(update) }
}
func token() throws -> String {
    var data = [UInt8](repeating: 0, count: 32)
    guard SecRandomCopyBytes(kSecRandomDefault, data.count, &data) == errSecSuccess else { throw ConfigError.random }
    return data.map { String(format: "%02x", $0) }.joined()
}
func alert(_ title: String, _ body: String) {
    let a = NSAlert(); a.messageText = title; a.informativeText = body; a.runModal()
}
func chatGPTStatus() -> String {
    let id = "com.openai.chat"
    if NSRunningApplication.runningApplications(withBundleIdentifier: id).count > 0 { return "running" }
    return NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) == nil ? "not detected" : "installed"
}
func configure() throws {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.activate(ignoringOtherApps: true)
    var s = try load() ?? Settings()
    let local = NSButton(checkboxWithTitle: "Enable Premiere MCP", target: nil, action: nil)
    local.state = s.localEnabled ? .on : .off
    let access = NSPopUpButton(frame: .zero, pullsDown: false)
    access.addItems(withTitles: ["Inspect only", "Project operations", "Full editor access"])
    access.selectItem(at: ["inspect","project","full"].firstIndex(of: s.access) ?? 0)
    let remote = NSButton(checkboxWithTitle: "Enable OpenAI Secure MCP Tunnel", target: nil, action: nil)
    remote.state = s.tunnelEnabled ? .on : .off
    let tunnel = NSTextField(string: s.tunnelId); tunnel.placeholderString = "OpenAI tunnel ID"
    let key = NSSecureTextField(string: ""); key.placeholderString = s.runtimeKey.isEmpty ? "Runtime API key" : "Stored in Keychain; leave empty to retain"
    let folders = NSTextField(string: s.approvedRoots.joined(separator: "\n"))
    folders.placeholderString = "One absolute approved folder per line"
    folders.lineBreakMode = .byWordWrapping
    folders.maximumNumberOfLines = 4
    let stack = NSStackView(views: [local, access, NSTextField(labelWithString: "Approved media folders:"), folders, remote, tunnel, key, NSTextField(labelWithString: "ChatGPT desktop: " + chatGPTStatus())])
    stack.orientation = .vertical; stack.alignment = .leading; stack.spacing = 10
    stack.frame = NSRect(x: 0, y: 0, width: 450, height: 280)
    for f in [tunnel, key, folders] { f.widthAnchor.constraint(equalToConstant: 440).isActive = true }
    let a = NSAlert()
    a.messageText = "ApertureCut · AI connections"
    a.informativeText = "Choose what agents may do in the open editor. Full access allows all editor actions, including file reads and writes available to the editor. Project mode is a restricted command policy, not a macOS sandbox. No service starts at login."
    a.accessoryView = stack
    a.addButton(withTitle: "Save"); a.addButton(withTitle: "Cancel"); a.addButton(withTitle: "Choose folder…")
    while true {
        let response = a.runModal()
        if response == .alertThirdButtonReturn {
            let panel = NSOpenPanel()
            panel.canChooseDirectories = true; panel.canChooseFiles = false; panel.allowsMultipleSelection = true
            if panel.runModal() == .OK {
                folders.stringValue = (folders.stringValue.split(separator: "\n").map(String.init) + panel.urls.map { $0.resolvingSymlinksInPath().path }).joined(separator: "\n")
            }
            continue
        }
        guard response == .alertFirstButtonReturn else { return }
        break
    }
    s.localEnabled = local.state == .on
    s.access = ["inspect","project","full"][max(0, access.indexOfSelectedItem)]
    s.approvedRoots = folders.stringValue.split(separator: "\n").map { String($0).trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
    s.tunnelEnabled = s.localEnabled && remote.state == .on
    s.tunnelId = tunnel.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
    if !key.stringValue.isEmpty { s.runtimeKey = key.stringValue }
    if s.tunnelEnabled && (s.tunnelId.isEmpty || s.runtimeKey.isEmpty) { throw ConfigError.invalid }
    // Resolve only directories explicitly approved by the local operator.
    // The Rust gateway still rejects symlinks in all agent-supplied paths.
    var resolvedRoots: [String] = []
    for path in s.approvedRoots {
        var isDir: ObjCBool = false
        guard path.hasPrefix("/"), path != "/", FileManager.default.fileExists(atPath: path, isDirectory: &isDir), isDir.boolValue else { throw ConfigError.invalid }
        let resolved = URL(fileURLWithPath: path, isDirectory: true).resolvingSymlinksInPath().standardizedFileURL.path
        guard resolved != "/", FileManager.default.fileExists(atPath: resolved, isDirectory: &isDir), isDir.boolValue else { throw ConfigError.invalid }
        if !resolvedRoots.contains(resolved) { resolvedRoots.append(resolved) }
    }
    s.approvedRoots = resolvedRoots
    if s.localEnabled && (s.access == "full" || s.tunnelEnabled) {
        let c = NSAlert(); c.messageText = "Confirm agent access"
        c.informativeText = s.access == "full" ? "Full access is powerful. Agents can edit projects and use the editor's file operations. Enabling the tunnel allows authorized remote clients to use the selected access." : "Allow your authorized OpenAI workspace to access the open editor through the official tunnel."
        c.addButton(withTitle: "Enable"); c.addButton(withTitle: "Cancel")
        guard c.runModal() == .alertFirstButtonReturn else { return }
    }
    if s.localBearer.isEmpty { s.localBearer = try token() }
    try save(s)
    alert("Saved", "Connections are active only while ApertureCut is open. Restart the editor if it is already running. Connect ChatGPT once using its official custom MCP tunnel settings.")
}
func writeJSON<T: Encodable>(_ value: T) throws {
    let data = try JSONEncoder().encode(value)
    FileHandle.standardOutput.write(data)
}
func supervise() throws {
    guard let s = try load(), s.localEnabled, s.tunnelEnabled,
        !s.tunnelId.isEmpty, !s.runtimeKey.isEmpty else { throw ConfigError.invalid }
    let executable = URL(fileURLWithPath: CommandLine.arguments[0]).deletingLastPathComponent()
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("aperture-tunnel-" + UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    defer { try? FileManager.default.removeItem(at: dir) }
    let cfg = dir.appendingPathComponent("config.yaml")
    try Data("{}\n".utf8).write(to: cfg, options: .atomic)
    try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: cfg.path)
    let p = Process()
    p.executableURL = executable.appendingPathComponent("tunnel-client")
    p.arguments = ["run","--config",cfg.path,"--control-plane.tunnel-id",s.tunnelId,
        "--mcp.server-url","http://127.0.0.1:19790/mcp",
        "--mcp.extra-headers","Authorization: env:APERTURE_AUTH",
        "--mcp.discovery-extra-headers","Authorization: env:APERTURE_AUTH",
        "--health.listen-addr","127.0.0.1:0",
        "--health.url-file",dir.appendingPathComponent("health.url").path]
    var env = ProcessInfo.processInfo.environment.filter { ["HOME","USER","PATH","TMPDIR","LANG"].contains($0.key) }
    env["CONTROL_PLANE_API_KEY"] = s.runtimeKey
    env["APERTURE_AUTH"] = "Bearer " + s.localBearer
    p.environment = env
    p.standardOutput = FileHandle.nullDevice; p.standardError = FileHandle.nullDevice
    p.standardInput = FileHandle.nullDevice
    try p.run()
    let stop = DispatchSemaphore(value: 0)
    DispatchQueue.global().async {
        _ = FileHandle.standardInput.readDataToEndOfFile()
        stop.signal()
    }
    while p.isRunning {
        if stop.wait(timeout: .now() + 0.5) == .success {
            if p.isRunning { p.terminate() }
            for _ in 0..<20 { if !p.isRunning { break }; Thread.sleep(forTimeInterval: 0.1) }
            if p.isRunning { Darwin.kill(p.processIdentifier, SIGKILL) }
            break
        }
    }
    p.waitUntilExit()
}
do {
    switch CommandLine.arguments.dropFirst().first ?? "--configure" {
    case "--load":
        guard let s = try load() else { exit(2) }
        try writeJSON(RuntimeSettings(localEnabled: s.localEnabled, access: s.access, approvedRoots: s.approvedRoots, tunnelEnabled: s.tunnelEnabled, localBearer: s.localBearer))
    case "--local-token":
        guard let s = try load(), s.localEnabled, s.localBearer.count == 64 else { exit(2) }
        print(s.localBearer)
    case "--detect-clients": print(chatGPTStatus())
    case "--tunnel-supervise": try supervise()
    case "--configure": try configure()
    default: exit(64)
    }
} catch {
    if CommandLine.arguments.contains("--configure") { alert("Configuration not saved", "Check Keychain access and the connection settings.") }
    fputs("ApertureCut configuration operation failed.\n", stderr)
    exit(1)
}
