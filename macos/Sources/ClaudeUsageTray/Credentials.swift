import Foundation
import Security
import UsageCore

/// Reads the Claude Code OAuth token. The token is never printed or logged.
///
/// Order:
/// 1. ~/.claude/.credentials.json (same file as on Linux, if it exists).
/// 2. The macOS Keychain item that Claude Code uses ("Claude Code-credentials").
///    The first time, macOS asks whether this app may read it.
enum Credentials {
    static let keychainService = "Claude Code-credentials"

    static func claudeConfigDirectory() -> URL {
        if let dir = ProcessInfo.processInfo.environment["CLAUDE_CONFIG_DIR"] {
            return URL(fileURLWithPath: dir, isDirectory: true)
        }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude")
    }

    static func loadToken() throws -> String {
        let file = claudeConfigDirectory().appendingPathComponent(".credentials.json")
        if let data = try? Data(contentsOf: file), let token = try? tokenFromJSON(data) {
            return token
        }
        return try tokenFromJSON(try keychainData())
    }

    private static func keychainData() throws -> Data {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess,
              let data = item as? Data
        else { throw ApiError.credentials }
        return data
    }
}
