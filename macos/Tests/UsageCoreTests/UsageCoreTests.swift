import XCTest
@testable import UsageCore

final class UsageTests: XCTestCase {
    func testParsesResponseWithWindows() throws {
        let body = """
        {"five_hour": {"utilization": 42.5, "resets_at": "2026-12-10T15:00:00.000000+00:00"},
         "seven_day": {"utilization": 10, "resets_at": null}}
        """
        let u = try parseUsage(Data(body.utf8))
        XCTAssertEqual(u.fiveHour.fraction, 0.425, accuracy: 1e-9)
        XCTAssertEqual(u.fiveHour.resetsAt, parseISODate("2026-12-10T15:00:00Z"))
        XCTAssertEqual(u.sevenDay.fraction, 0.10, accuracy: 1e-9)
        XCTAssertNil(u.sevenDay.resetsAt)
    }

    func testMissingWindowCountsAsZero() throws {
        let u = try parseUsage(Data("{}".utf8))
        XCTAssertEqual(u.fiveHour.fraction, 0)
        XCTAssertNil(u.sevenDay.resetsAt)
    }

    func testInvalidDateIsParseError() {
        let body = #"{"five_hour": {"utilization": 1, "resets_at": "yesterday"}}"#
        XCTAssertThrowsError(try parseUsage(Data(body.utf8))) { XCTAssertEqual($0 as? ApiError, .parse) }
    }

    func testParsesDatesWithAndWithoutFraction() {
        let plain = parseISODate("2026-12-10T15:00:00Z")
        XCTAssertNotNil(plain)
        XCTAssertEqual(parseISODate("2026-12-10T15:00:00.123456+00:00"), plain)
        XCTAssertEqual(parseISODate("2026-12-10T16:00:00+01:00"), plain)
    }

    func testExtractsToken() throws {
        let json = #"{"claudeAiOauth": {"accessToken": "test-token"}}"#
        XCTAssertEqual(try tokenFromJSON(Data(json.utf8)), "test-token")
    }

    func testMissingTokenIsCredentialsError() {
        XCTAssertThrowsError(try tokenFromJSON(Data(#"{"claudeAiOauth": {}}"#.utf8))) {
            XCTAssertEqual($0 as? ApiError, .credentials)
        }
        XCTAssertEqual(ApiError.credentials.label, "no credentials")
    }

    func testBackoffDoublesAndIsCapped() {
        XCTAssertEqual(backoffFor(consecutive: 1), 300)
        XCTAssertEqual(backoffFor(consecutive: 2), 600)
        XCTAssertEqual(backoffFor(consecutive: 3), 1200)
        XCTAssertEqual(backoffFor(consecutive: 4), 2400)
        XCTAssertEqual(backoffFor(consecutive: 5), 3600)
        XCTAssertEqual(backoffFor(consecutive: 50), 3600)
    }
}

final class ConfigTests: XCTestCase {
    func testPartialJSONFillsDefaults() throws {
        let c = try Config.parse(Data(#"{"refresh_seconds": 120}"#.utf8))
        XCTAssertEqual(c.refreshSeconds, 120)
        XCTAssertEqual(c.limit5hTokens, Config.defaults.limit5hTokens)
    }

    func testInvalidJSONIsAnError() {
        XCTAssertThrowsError(try Config.parse(Data("{not json".utf8)))
    }

    func testZeroRefreshUsesMinimum() {
        var c = Config.defaults
        c.refreshSeconds = 0
        XCTAssertEqual(c.refreshInterval, TimeInterval(Config.minRefreshSeconds))
    }

    func testCreatesFileIfMissing() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let url = dir.appendingPathComponent("config.json")
        XCTAssertEqual(Config.loadOrCreate(at: url), Config.defaults)
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path))
        try? FileManager.default.removeItem(at: dir)
    }
}

final class LocalEstimateTests: XCTestCase {
    private func date(_ s: String) -> Date { parseISODate(s)! }

    private func line(id: String?, request: String, ts: String, input: Int, cacheRead: Int = 0) -> String {
        let idPart = id.map { #""id": "\#($0)", "# } ?? ""
        return #"{"type": "assistant", "requestId": "\#(request)", "timestamp": "\#(ts)", "message": {\#(idPart)"usage": {"input_tokens": \#(input), "output_tokens": 0, "cache_creation_input_tokens": 0, "cache_read_input_tokens": \#(cacheRead)}}}"#
    }

    func testMessagesWithin5hFormOneBlock() {
        let events = [UsageEvent(timestamp: date("2026-12-10T10:20:00Z"), tokens: 100),
                      UsageEvent(timestamp: date("2026-12-10T12:00:00Z"), tokens: 50)]
        let e = LocalEstimate.compute(events: events, now: date("2026-12-10T13:00:00Z"))
        XCTAssertEqual(e.tokens5h, 150)
        // The block starts on the hour (10:00), so it expires at 15:00.
        XCTAssertEqual(e.reset5h, date("2026-12-10T15:00:00Z"))
    }

    func testMessageAfterExpiryOpensNewBlock() {
        let events = [UsageEvent(timestamp: date("2026-12-10T08:00:00Z"), tokens: 100),
                      UsageEvent(timestamp: date("2026-12-10T13:30:00Z"), tokens: 40)]
        let e = LocalEstimate.compute(events: events, now: date("2026-12-10T14:00:00Z"))
        XCTAssertEqual(e.tokens5h, 40)
        XCTAssertEqual(e.reset5h, date("2026-12-10T18:00:00Z"))
        XCTAssertEqual(e.tokensWeek, 140)
    }

    func testExpiredBlockIsNotCounted() {
        let events = [UsageEvent(timestamp: date("2026-12-10T08:00:00Z"), tokens: 100)]
        let e = LocalEstimate.compute(events: events, now: date("2026-12-10T14:00:00Z"))
        XCTAssertEqual(e.tokens5h, 0)
        XCTAssertNil(e.reset5h)
    }

    func testWeekExcludesEventsOlderThan7Days() {
        let events = [UsageEvent(timestamp: date("2026-12-01T10:00:00Z"), tokens: 999),
                      UsageEvent(timestamp: date("2026-12-09T10:00:00Z"), tokens: 10)]
        let e = LocalEstimate.compute(events: events, now: date("2026-12-10T10:00:00Z"))
        XCTAssertEqual(e.tokensWeek, 10)
        XCTAssertEqual(e.resetWeek, date("2026-12-16T10:00:00Z"))
    }

    func testDedupesByMessageIdAndRequestId() {
        var seen = Set<String>()
        let l = line(id: "m1", request: "r1", ts: "2026-12-10T10:00:00Z", input: 5)
        let events = LocalEstimate.parseEvents(lines: [l, l], countCacheReads: false, seen: &seen)
        XCTAssertEqual(events.count, 1)
    }

    func testNoMessageIdIsNotDeduplicated() {
        var seen = Set<String>()
        let l = line(id: nil, request: "r1", ts: "2026-12-10T10:00:00Z", input: 5)
        let events = LocalEstimate.parseEvents(lines: [l, l], countCacheReads: false, seen: &seen)
        XCTAssertEqual(events.count, 2)
    }

    func testCacheReadsOnlyWhenConfigured() {
        var seen = Set<String>()
        let l = line(id: nil, request: "r", ts: "2026-12-10T10:00:00Z", input: 5, cacheRead: 100)
        XCTAssertEqual(LocalEstimate.parseEvents(lines: [l], countCacheReads: false, seen: &seen).first?.tokens, 5)
        XCTAssertEqual(LocalEstimate.parseEvents(lines: [l], countCacheReads: true, seen: &seen).first?.tokens, 105)
    }

    func testIgnoresNonAssistantLines() {
        var seen = Set<String>()
        let user = #"{"type": "user", "timestamp": "2026-12-10T10:00:00Z", "message": {"usage": {"input_tokens": 5}}}"#
        XCTAssertTrue(LocalEstimate.parseEvents(lines: [user, "not json"], countCacheReads: false, seen: &seen).isEmpty)
    }
}

final class ServiceStatusTests: XCTestCase {
    private let summaryJSON = """
    {"status":{"description":"Partial System Outage"},"components":[
    {"name":"claude.ai","status":"operational","group":false},
    {"name":"Claude API (api.anthropic.com)","status":"operational","group":false},
    {"name":"Claude Code","status":"degraded_performance","group":false}],
    "incidents":[{"name":"Elevated errors","status":"investigating"}]}
    """

    private let availabilityJSON = """
    {"groups":[
    {"name":"Claude Code","components":[{"uptime_30d":99.96}]},
    {"name":"Claude API (api.anthropic.com)","components":[{"uptime_30d":99.97},{"uptime_30d":99.95}]}
    ]}
    """

    func testParsesSummaryAndAvailability() throws {
        let (overall, components, incident) = try parseSummaryJSON(Data(summaryJSON.utf8))
        XCTAssertEqual(overall, "Partial System Outage")
        XCTAssertEqual(components.count, 3)
        XCTAssertEqual(incident, "Elevated errors")
        let (code, api) = try parseAvailabilityJSON(Data(availabilityJSON.utf8))
        XCTAssertEqual(code, 99.96)
        XCTAssertEqual(api, 99.95)
    }
}

final class MenuTextTests: XCTestCase {
    private let utc = TimeZone(identifier: "UTC")!

    func testFormatsTokensAndTime() {
        let now = parseISODate("2026-12-10T12:00:00Z")!
        XCTAssertEqual(MenuText.tokens(1_500_000), "1.50M")
        XCTAssertEqual(MenuText.tokens(300_000), "300k")
        XCTAssertEqual(MenuText.timeLeft(nil, now: now), "—")
        XCTAssertEqual(MenuText.timeLeft(now.addingTimeInterval(125 * 60), now: now), "2h 05m")
        XCTAssertEqual(MenuText.timeLeft(now.addingTimeInterval(27 * 3600), now: now), "1d 3h")
        XCTAssertEqual(MenuText.age(since: now, now: now), "less than 1 min ago")
        XCTAssertEqual(MenuText.age(since: now.addingTimeInterval(-130 * 60), now: now), "2h 10m ago")
    }

    func testAPISnapshotLines() {
        let now = parseISODate("2026-12-10T12:00:00Z")!
        let u = Usage(fiveHour: Window(fraction: 0.29, resetsAt: now.addingTimeInterval(3600)),
                      sevenDay: Window(fraction: 0.33, resetsAt: nil))
        let s = MenuText.fromAPI(u, now: now, updated: now.addingTimeInterval(-420),
                                 error: "HTTP 429", timeZone: utc)
        XCTAssertEqual(s.title, "29% · 33%")
        XCTAssertEqual(s.lines[0], "5h session: 29% · resets 13:00 (in 1h 00m)")
        XCTAssertEqual(s.lines[1], "Week: 33% · resets — (in —)")
        XCTAssertEqual(s.lines[2], "Last real data: 7 min ago (API: HTTP 429)")
    }
}
