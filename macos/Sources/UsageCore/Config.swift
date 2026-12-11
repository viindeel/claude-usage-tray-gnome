import Foundation

/// User configuration, shared with the Linux versions:
/// ~/.config/claude-usage-tray/config.json
public struct Config: Codable, Equatable {
    public var limit5hTokens: Int
    public var limitWeekTokens: Int
    public var countCacheReads: Bool
    public var refreshSeconds: Int

    public static let defaults = Config(
        limit5hTokens: 2_000_000,
        limitWeekTokens: 20_000_000,
        countCacheReads: false,
        refreshSeconds: 60
    )

    public init(limit5hTokens: Int, limitWeekTokens: Int, countCacheReads: Bool, refreshSeconds: Int) {
        self.limit5hTokens = limit5hTokens
        self.limitWeekTokens = limitWeekTokens
        self.countCacheReads = countCacheReads
        self.refreshSeconds = refreshSeconds
    }

    enum CodingKeys: String, CodingKey {
        case limit5hTokens = "limit_5h_tokens"
        case limitWeekTokens = "limit_week_tokens"
        case countCacheReads = "count_cache_reads"
        case refreshSeconds = "refresh_seconds"
    }

    /// Missing keys take their default value.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Config.defaults
        limit5hTokens = try c.decodeIfPresent(Int.self, forKey: .limit5hTokens) ?? d.limit5hTokens
        limitWeekTokens = try c.decodeIfPresent(Int.self, forKey: .limitWeekTokens) ?? d.limitWeekTokens
        countCacheReads = try c.decodeIfPresent(Bool.self, forKey: .countCacheReads) ?? d.countCacheReads
        refreshSeconds = try c.decodeIfPresent(Int.self, forKey: .refreshSeconds) ?? d.refreshSeconds
    }

    public static let minRefreshSeconds = 30

    /// Interval between usage refreshes; never less than [`minRefreshSeconds`].
    public var refreshInterval: TimeInterval {
        TimeInterval(max(refreshSeconds, Config.minRefreshSeconds))
    }

    public static var defaultURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/claude-usage-tray/config.json")
    }

    public static var claudeProjectsDirectory: URL {
        let base: URL
        if let dir = ProcessInfo.processInfo.environment["CLAUDE_CONFIG_DIR"] {
            base = URL(fileURLWithPath: dir, isDirectory: true)
        } else {
            base = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude")
        }
        return base.appendingPathComponent("projects")
    }

    public static func parse(_ data: Data) throws -> Config {
        try JSONDecoder().decode(Config.self, from: data)
    }

    /// Loads the configuration. If the file does not exist, it is created with the defaults.
    /// If it exists but is invalid, the defaults are used without overwriting it.
    public static func loadOrCreate(at url: URL = Config.defaultURL) -> Config {
        if let data = try? Data(contentsOf: url) {
            return (try? parse(data)) ?? defaults
        }
        do {
            try FileManager.default.createDirectory(
                at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(defaults).write(to: url, options: .atomic)
        } catch {
            // Not fatal: the defaults are still used.
        }
        return defaults
    }
}
