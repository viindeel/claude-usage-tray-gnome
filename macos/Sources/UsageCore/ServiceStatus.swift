import Foundation

/// Public Claude service status (status.claude.com + availability metrics).
public struct ServiceStatusSnapshot: Equatable, Sendable {
    public var overall: String
    public var components: [ComponentStatus]
    public var firstIncidentTitle: String?
    public var claudeCodeUptime30d: Double?
    public var apiUptime30d: Double?
    public var checkedAt: Date?
    public var stale: Bool
    public var fetchError: String?

    public init(
        overall: String = "Unknown",
        components: [ComponentStatus] = [],
        firstIncidentTitle: String? = nil,
        claudeCodeUptime30d: Double? = nil,
        apiUptime30d: Double? = nil,
        checkedAt: Date? = nil,
        stale: Bool = false,
        fetchError: String? = "not checked yet"
    ) {
        self.overall = overall
        self.components = components
        self.firstIncidentTitle = firstIncidentTitle
        self.claudeCodeUptime30d = claudeCodeUptime30d
        self.apiUptime30d = apiUptime30d
        self.checkedAt = checkedAt
        self.stale = stale
        self.fetchError = fetchError
    }
}

public struct ComponentStatus: Equatable, Sendable {
    public var name: String
    public var status: String

    public init(name: String, status: String) {
        self.name = name
        self.status = status
    }
}

private let watchedComponents = [
    "Claude Code",
    "Claude API (api.anthropic.com)",
    "claude.ai",
]

public func statusIndicator(_ status: String) -> String {
    switch status {
    case "operational": return "🟢"
    case "degraded_performance": return "🟡"
    case "partial_outage": return "🟠"
    case "major_outage": return "🔴"
    case "under_maintenance": return "🔵"
    default: return "⚪"
    }
}

public func statusLabel(_ status: String) -> String {
    switch status {
    case "operational": return "operational"
    case "degraded_performance": return "degraded"
    case "partial_outage": return "partial outage"
    case "major_outage": return "major outage"
    case "under_maintenance": return "maintenance"
    default: return status
    }
}

enum ServiceStatusError: Error {
    case network, parse
    case http(Int)

    var label: String {
        switch self {
        case .network: return "network"
        case .parse: return "invalid response"
        case .http(let c): return "HTTP \(c)"
        }
    }
}

private struct SummaryRoot: Decodable {
    struct Status: Decodable { let description: String? }
    struct Component: Decodable {
        let name: String
        let status: String
        let group: Bool?
    }
    struct Incident: Decodable {
        let name: String
        let status: String?
    }
    let status: Status?
    let components: [Component]?
    let incidents: [Incident]?
}

private struct AvailabilityRoot: Decodable {
    struct Group: Decodable {
        let name: String?
        let components: [Component]?
    }
    struct Component: Decodable { let uptime_30d: Double? }
    let groups: [Group]?
}

public func parseSummaryJSON(_ data: Data) throws -> (String, [ComponentStatus], String?) {
    let root = try JSONDecoder().decode(SummaryRoot.self, from: data)
    let overall = root.status?.description ?? "Unknown"
    let all = root.components ?? []
    var components: [ComponentStatus] = []
    for wanted in watchedComponents {
        if let c = all.first(where: { !($0.group ?? false) && $0.name == wanted }) {
            components.append(ComponentStatus(name: c.name, status: c.status))
        }
    }
    let incident = root.incidents?.first(where: {
        $0.status != "resolved" && $0.status != "postmortem"
    })?.name
    return (overall, components, incident)
}

public func parseAvailabilityJSON(_ data: Data) throws -> (Double?, Double?) {
    let root = try JSONDecoder().decode(AvailabilityRoot.self, from: data)
    let code = groupMinUptime30d(root, groupName: "Claude Code")
    let api = groupMinUptime30d(root, groupName: "Claude API (api.anthropic.com)")
    return (code, api)
}

private func groupMinUptime30d(_ root: AvailabilityRoot, groupName: String) -> Double? {
    guard let group = root.groups?.first(where: { $0.name == groupName }),
          let comps = group.components else { return nil }
    return comps.compactMap(\.uptime_30d).min()
}

public func buildServiceStatusSnapshot(
    summaryData: Data,
    availabilityData: Data?,
    checkedAt: Date
) throws -> ServiceStatusSnapshot {
    let (overall, components, incident) = try parseSummaryJSON(summaryData)
    var code: Double?
    var api: Double?
    if let availabilityData {
        let parsed = try parseAvailabilityJSON(availabilityData)
        code = parsed.0
        api = parsed.1
    }
    return ServiceStatusSnapshot(
        overall: overall,
        components: components,
        firstIncidentTitle: incident,
        claudeCodeUptime30d: code,
        apiUptime30d: api,
        checkedAt: checkedAt,
        stale: false,
        fetchError: nil
    )
}

public func serviceStatusMenuLines(_ snap: ServiceStatusSnapshot, now: Date) -> [String] {
    var lines = ["Overall: \(snap.overall)"]
    for c in snap.components {
        let short: String
        switch c.name {
        case "Claude API (api.anthropic.com)": short = "Claude API"
        default: short = c.name
        }
        lines.append("  \(statusIndicator(c.status)) \(short) — \(statusLabel(c.status))")
    }
    if let title = snap.firstIncidentTitle {
        let t = title.count > 72 ? String(title.prefix(69)) + "…" : title
        lines.append("  Incident: \(t)")
    }
    if let p = snap.claudeCodeUptime30d {
        lines.append(String(format: "  Claude Code 30d success: %.2f%%", p))
    }
    if let p = snap.apiUptime30d {
        lines.append(String(format: "  Claude API 30d success: %.2f%%", p))
    }
    if let at = snap.checkedAt {
        let age = MenuText.age(since: at, now: now)
        if snap.stale, let err = snap.fetchError {
            lines.append("  Last check: \(age) (\(err))")
        } else if let err = snap.fetchError {
            lines.append("  Last check: \(age) (\(err))")
        } else {
            lines.append("  Checked \(age)")
        }
    } else if let err = snap.fetchError {
        lines.append("  Status unavailable (\(err))")
    } else {
        lines.append("  Status unavailable")
    }
    return lines
}

/// Polls status.claude.com in the background (summary every 5 min, availability hourly).
public actor ServiceStatusPoller {
    private let summaryURL = URL(string: "https://status.claude.com/api/v2/summary.json")!
    private let availabilityURL =
        URL(string: "https://assets.claude.ai/statuspage/availability.json")!
    private let summaryInterval: TimeInterval = 300
    private let availabilityInterval: TimeInterval = 3600

    private var snapshot = ServiceStatusSnapshot()
    private var nextAvailability = Date.distantPast
    private var task: Task<Void, Never>?

    public init() {}

    public func currentSnapshot() -> ServiceStatusSnapshot { snapshot }

    public func start(onUpdate: @escaping @Sendable () -> Void) {
        task?.cancel()
        task = Task { [summaryURL, availabilityURL] in
            while !Task.isCancelled {
                await self.poll(onUpdate: onUpdate)
                try? await Task.sleep(nanoseconds: UInt64(self.summaryInterval * 1_000_000_000))
            }
        }
    }

  public func stop() { task?.cancel() }

    private func poll(onUpdate: @escaping @Sendable () -> Void) async {
        let now = Date()
        do {
            let summary = try await fetch(url: summaryURL)
            let availability: Data?
            if now >= nextAvailability {
                nextAvailability = now.addingTimeInterval(availabilityInterval)
                availability = try? await fetch(url: availabilityURL)
            } else {
                availability = nil
            }
            var snap = try buildServiceStatusSnapshot(
                summaryData: summary,
                availabilityData: availability,
                checkedAt: now
            )
            if availability == nil {
                snap.claudeCodeUptime30d = snap.claudeCodeUptime30d ?? snapshot.claudeCodeUptime30d
                snap.apiUptime30d = snap.apiUptime30d ?? snapshot.apiUptime30d
            }
            snapshot = snap
        } catch let err as ServiceStatusError {
            markStale(err.label)
        } catch {
            markStale(ServiceStatusError.network.label)
        }
        onUpdate()
    }

    private func markStale(_ err: String) {
        if snapshot.checkedAt != nil {
            snapshot.stale = true
            snapshot.fetchError = err
        } else {
            snapshot = ServiceStatusSnapshot(fetchError: err)
        }
    }

    private func fetch(url: URL) async throws -> Data {
        var request = URLRequest(url: url, timeoutInterval: 15)
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("claude-usage-tray/2.1.0 (status poll)", forHTTPHeaderField: "User-Agent")
        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await URLSession.shared.data(for: request)
        } catch {
            throw ServiceStatusError.network
        }
        guard let http = response as? HTTPURLResponse else { throw ServiceStatusError.network }
        guard (200..<300).contains(http.statusCode) else {
            throw ServiceStatusError.http(http.statusCode)
        }
        return data
    }
}