import Foundation
#if canImport(WatchConnectivity)
import WatchConnectivity
#endif

/// iOS WatchConnectivity + ActivityKit Live Activity bridge for Apple Watch.
/// Enforces strict < 512 UTF-8 byte compact frames and `rk >= 2` wrist circuit-breaker rules.
public final class MagpieWatchConnectivityBridge: NSObject {
    public static let maxPayloadBytes = 512

    public override init() {
        super.init()
    }

    public func validateCompactFrame(_ compactJson: String) throws -> Data {
        guard let data = compactJson.data(using: .utf8), data.count < Self.maxPayloadBytes else {
            throw NSError(
                domain: "MagpieWatchConnectivity",
                code: 413,
                userInfo: [NSLocalizedDescriptionKey: "Wearable compact frame must be < 512 UTF-8 bytes"]
            )
        }
        return data
    }

    public func buildTransferPayload(
        compactJson: String,
        riskRank: Int,
        quotaMinPct: Double?
    ) throws -> [String: Any] {
        _ = try validateCompactFrame(compactJson)
        var payload: [String: Any] = [
            "frame": compactJson,
            "canApproveOnWrist": riskRank < 2,
            "surface": "watchos"
        ]
        if let q = quotaMinPct {
            payload["quotaMinPct"] = q
        }
        return payload
    }
}
