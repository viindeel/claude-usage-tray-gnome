import Foundation

/// What the menu bar shows after each refresh.
public struct Snapshot: Equatable {
    public var fiveHour: Double
    public var week: Double
    /// Informational menu lines (shown disabled).
    public var lines: [String]

    /// Short text next to the icon: "21% · 33%".
    public var title: String {
        String(format: "%.0f%% · %.0f%%", fiveHour * 100, week * 100)
    }
}

public enum MenuText {
    /// Short token format: "1.50M" or "300k".
    public static func tokens(_ n: Int) -> String {
        n >= 1_000_000
            ? String(format: "%.2fM", Double(n) / 1e6)
            : String(format: "%.0fk", Double(n) / 1e3)
    }

    /// Time until `date` as "2h 05m" or "1d 3h"; "—" if there is no date.
    public static func timeLeft(_ date: Date?, now: Date) -> String {
        guard let date else { return "—" }
        let minutes = max(Int(date.timeIntervalSince(now)) / 60, 0)
        return minutes >= 1440
            ? "\(minutes / 1440)d \(minutes % 1440 / 60)h"
            : String(format: "%dh %02dm", minutes / 60, minutes % 60)
    }

    /// Age of a data point: "less than 1 min ago", "7 min ago", "2h 10m ago".
    public static func age(since then: Date, now: Date) -> String {
        let minutes = max(Int(now.timeIntervalSince(then)) / 60, 0)
        switch minutes {
        case 0: return "less than 1 min ago"
        case 1...59: return "\(minutes) min ago"
        default: return String(format: "%dh %02dm ago", minutes / 60, minutes % 60)
        }
    }

    static func local(_ date: Date?, format: String, timeZone: TimeZone) -> String {
        guard let date else { return "—" }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.timeZone = timeZone
        f.dateFormat = format
        return f.string(from: date)
    }

    /// Menu built from real API data. `error` is set when the data is the last good one.
    public static func fromAPI(_ u: Usage, now: Date, updated: Date, error: String?,
                               timeZone: TimeZone = .current) -> Snapshot {
        let status = error.map { "Last real data: \(age(since: updated, now: now)) (API: \($0))" }
            ?? "Updated \(local(updated, format: "HH:mm:ss", timeZone: timeZone))"
        let lines = [
            String(format: "5h session: %.0f%% · resets %@ (in %@)", u.fiveHour.fraction * 100,
                   local(u.fiveHour.resetsAt, format: "HH:mm", timeZone: timeZone),
                   timeLeft(u.fiveHour.resetsAt, now: now)),
            String(format: "Week: %.0f%% · resets %@ (in %@)", u.sevenDay.fraction * 100,
                   local(u.sevenDay.resetsAt, format: "dd/MM HH:mm", timeZone: timeZone),
                   timeLeft(u.sevenDay.resetsAt, now: now)),
            status,
        ]
        return Snapshot(fiveHour: u.fiveHour.fraction, week: u.sevenDay.fraction, lines: lines)
    }

    /// Menu built from the local estimate, used only when there has never been real data.
    public static func fromEstimate(_ e: Estimate, config: Config, now: Date, error: String) -> Snapshot {
        let p5 = Double(e.tokens5h) / Double(max(config.limit5hTokens, 1))
        let pw = Double(e.tokensWeek) / Double(max(config.limitWeekTokens, 1))
        let lines = [
            String(format: "5h session: %.0f%% (estimated: %@ / %@) · resets in %@", p5 * 100,
                   tokens(e.tokens5h), tokens(config.limit5hTokens), timeLeft(e.reset5h, now: now)),
            String(format: "Week: %.0f%% (estimated: %@ / %@) · resets in %@", pw * 100,
                   tokens(e.tokensWeek), tokens(config.limitWeekTokens), timeLeft(e.resetWeek, now: now)),
            "No API data (\(error)): limits are approximate",
        ]
        return Snapshot(fiveHour: p5, week: pw, lines: lines)
    }
}
