import Foundation
import UsageCore

/// Client for the (undocumented) Claude Code usage endpoint, with exponential
/// backoff after HTTP 429. It returns to normal after the first successful response.
actor UsageClient {
    private let url = URL(string: "https://api.anthropic.com/api/oauth/usage")!
    private var backoffUntil: Date?
    private var consecutive429 = 0
    private let authBackoff: TimeInterval = 1800

    func fetch() async throws -> Usage {
        if let until = backoffUntil, Date() < until { throw ApiError.backoff }
        backoffUntil = nil

        let token = try Credentials.loadToken()
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("oauth-2025-04-20", forHTTPHeaderField: "anthropic-beta")
        request.setValue("claude-code/2.1.0", forHTTPHeaderField: "User-Agent")
        request.setValue("application/json", forHTTPHeaderField: "Accept")

        let result: (Data, URLResponse)
        do {
            result = try await URLSession.shared.data(for: request)
        } catch {
            throw ApiError.network
        }
        let (data, response) = result
        guard let http = response as? HTTPURLResponse else { throw ApiError.network }

        switch http.statusCode {
        case 200..<300:
            let usage = try parseUsage(data)
            consecutive429 = 0
            return usage
        case 401, 403:
            backoffUntil = Date().addingTimeInterval(authBackoff)
            throw ApiError.authInvalid
        case 429:
            consecutive429 += 1
            var wait = backoffFor(consecutive: consecutive429)
            // If the server sends Retry-After (in seconds), honour it when it is longer.
            if let header = http.value(forHTTPHeaderField: "Retry-After"),
               let seconds = TimeInterval(header.trimmingCharacters(in: .whitespaces)) {
                wait = max(wait, seconds)
            }
            backoffUntil = Date().addingTimeInterval(wait)
            throw ApiError.rateLimited
        default:
            throw ApiError.http(http.statusCode)
        }
    }
}
