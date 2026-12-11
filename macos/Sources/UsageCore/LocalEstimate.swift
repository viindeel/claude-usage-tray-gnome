import Foundation

/// Local token estimate from ~/.claude/projects/**/*.jsonl.
/// Only used as a fallback when the usage endpoint has never answered.
public struct UsageEvent: Equatable {
    public let timestamp: Date
    public let tokens: Int

    public init(timestamp: Date, tokens: Int) {
        self.timestamp = timestamp
        self.tokens = tokens
    }
}

public struct Estimate: Equatable {
    public var tokens5h: Int
    public var reset5h: Date?
    public var tokensWeek: Int
    public var resetWeek: Date?
}

public enum LocalEstimate {
    static let block: TimeInterval = 5 * 3600
    static let week: TimeInterval = 7 * 86400

    /// Reads JSONL lines and returns the usage events of assistant messages.
    /// Repeated messages (same message.id and requestId) are counted once;
    /// messages without a message.id are not deduplicated.
    public static func parseEvents<S: Sequence>(
        lines: S, countCacheReads: Bool, seen: inout Set<String>
    ) -> [UsageEvent] where S.Element: StringProtocol {
        var events: [UsageEvent] = []
        for line in lines {
            guard line.contains("\"usage\""),
                  let data = String(line).data(using: .utf8),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  obj["type"] as? String == "assistant",
                  let message = obj["message"] as? [String: Any],
                  let usage = message["usage"] as? [String: Any],
                  let tsString = obj["timestamp"] as? String,
                  let ts = parseISODate(tsString)
            else { continue }

            if let id = message["id"] as? String {
                let key = id + "|" + ((obj["requestId"] as? String) ?? "")
                if seen.contains(key) { continue }
                seen.insert(key)
            }

            func n(_ k: String) -> Int { (usage[k] as? NSNumber)?.intValue ?? 0 }
            var tokens = n("input_tokens") + n("output_tokens") + n("cache_creation_input_tokens")
            if countCacheReads { tokens += n("cache_read_input_tokens") }
            events.append(UsageEvent(timestamp: ts, tokens: tokens))
        }
        return events
    }

    /// Truncates a date to the start of its hour (UTC).
    static func truncateToHour(_ d: Date) -> Date {
        Date(timeIntervalSince1970: (d.timeIntervalSince1970 / 3600).rounded(.down) * 3600)
    }

    /// Computes the active 5-hour block and the weekly window (last 7 days).
    /// `events` must be sorted by date.
    public static func compute(events: [UsageEvent], now: Date) -> Estimate {
        let weekStart = now.addingTimeInterval(-week)
        let inWeek = events.filter { $0.timestamp > weekStart }
        let tokensWeek = inWeek.reduce(0) { $0 + $1.tokens }
        let resetWeek = inWeek.first.map { $0.timestamp.addingTimeInterval(week) }

        // A block starts at the hour of the first message after the previous one expired.
        var start: Date?
        var total = 0
        for e in events {
            if start == nil || e.timestamp >= start!.addingTimeInterval(block) {
                start = truncateToHour(e.timestamp)
                total = 0
            }
            total += e.tokens
        }
        if let s = start, now < s.addingTimeInterval(block) {
            return Estimate(tokens5h: total, reset5h: s.addingTimeInterval(block),
                            tokensWeek: tokensWeek, resetWeek: resetWeek)
        }
        return Estimate(tokens5h: 0, reset5h: nil, tokensWeek: tokensWeek, resetWeek: resetWeek)
    }

    /// Loads the events of all .jsonl files modified since `since - 1 day`, sorted by date.
    public static func loadEvents(since: Date, countCacheReads: Bool,
                                  root: URL = FileManager.default.homeDirectoryForCurrentUser
                                      .appendingPathComponent(".claude/projects")) -> [UsageEvent] {
        let cutoff = since.addingTimeInterval(-86400)
        guard let walker = FileManager.default.enumerator(
            at: root, includingPropertiesForKeys: [.contentModificationDateKey]) else { return [] }
        var seen = Set<String>()
        var events: [UsageEvent] = []
        for case let url as URL in walker where url.pathExtension == "jsonl" {
            let modified = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?
                .contentModificationDate ?? .distantPast
            guard modified >= cutoff, let data = try? Data(contentsOf: url) else { continue }
            let text = String(decoding: data, as: UTF8.self)
            events += parseEvents(lines: text.split(separator: "\n"),
                                  countCacheReads: countCacheReads, seen: &seen)
        }
        return events.sorted { $0.timestamp < $1.timestamp }
    }

    /// Full estimate read from ~/.claude/projects.
    public static func computeFromDisk(now: Date, countCacheReads: Bool) -> Estimate {
        let events = loadEvents(since: now.addingTimeInterval(-week), countCacheReads: countCacheReads)
        return compute(events: events, now: now)
    }
}
