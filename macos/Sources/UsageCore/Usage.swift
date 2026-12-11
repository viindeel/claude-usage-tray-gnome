import Foundation

/// One usage window (5-hour or weekly).
public struct Window: Equatable {
    /// Usage fraction (0.0 - 1.0; may exceed 1.0 if the server reports it that way).
    public var fraction: Double
    public var resetsAt: Date?

    public init(fraction: Double, resetsAt: Date?) {
        self.fraction = fraction
        self.resetsAt = resetsAt
    }
}

public struct Usage: Equatable {
    public var fiveHour: Window
    public var sevenDay: Window

    public init(fiveHour: Window, sevenDay: Window) {
        self.fiveHour = fiveHour
        self.sevenDay = sevenDay
    }
}

public enum ApiError: Error, Equatable {
    /// Token missing or unreadable (the label contains no sensitive data).
    case credentials
    case authInvalid
    case rateLimited
    case backoff
    case http(Int)
    case network
    case parse

    /// Short label, without sensitive data, for the menu.
    public var label: String {
        switch self {
        case .credentials: return "no credentials"
        case .authInvalid: return "token expired/invalid — open Claude Code"
        case .rateLimited: return "HTTP 429"
        case .backoff: return "waiting after 429"
        case .http(let code): return "HTTP \(code)"
        case .network: return "network"
        case .parse: return "invalid response"
        }
    }
}

private struct RawUsage: Decodable {
    let five_hour: RawWindow?
    let seven_day: RawWindow?
}

private struct RawWindow: Decodable {
    let utilization: Double?
    let resets_at: String?
}

/// Converts the JSON body of /api/oauth/usage into `Usage`.
public func parseUsage(_ data: Data) throws -> Usage {
    guard let raw = try? JSONDecoder().decode(RawUsage.self, from: data) else {
        throw ApiError.parse
    }
    let fiveHour = try window(raw.five_hour)
    let sevenDay = try window(raw.seven_day)
    return Usage(fiveHour: fiveHour, sevenDay: sevenDay)
}

private func window(_ raw: RawWindow?) throws -> Window {
    var resets: Date?
    if let s = raw?.resets_at, !s.isEmpty {
        guard let d = parseISODate(s) else { throw ApiError.parse }
        resets = d
    }
    return Window(fraction: (raw?.utilization ?? 0) / 100.0, resetsAt: resets)
}

/// Parses ISO 8601 dates such as "2026-12-10T15:00:00.000000+00:00" or "...Z".
/// Fractional seconds of any length are dropped first, because ISO8601DateFormatter
/// does not reliably accept more than three digits.
public func parseISODate(_ s: String) -> Date? {
    var text = s
    if let dot = text.firstIndex(of: "."), let tIndex = text.firstIndex(of: "T"), dot > tIndex {
        var end = text.index(after: dot)
        while end < text.endIndex, text[end].isNumber { end = text.index(after: end) }
        text.removeSubrange(dot..<end)
    }
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime]
    return formatter.date(from: text)
}

/// Extracts claudeAiOauth.accessToken from the Claude Code credentials JSON.
public func tokenFromJSON(_ data: Data) throws -> String {
    struct Creds: Decodable {
        struct OAuth: Decodable { let accessToken: String? }
        let claudeAiOauth: OAuth?
    }
    guard let creds = try? JSONDecoder().decode(Creds.self, from: data),
          let token = creds.claudeAiOauth?.accessToken, !token.isEmpty
    else { throw ApiError.credentials }
    return token
}

/// Wait after `consecutive` HTTP 429s in a row: 5, 10, 20, 40 and at most 60 minutes.
public func backoffFor(consecutive: Int) -> TimeInterval {
    let exponent = min(max(consecutive - 1, 0), 16)
    return min(300 * pow(2, Double(exponent)), 3600)
}
