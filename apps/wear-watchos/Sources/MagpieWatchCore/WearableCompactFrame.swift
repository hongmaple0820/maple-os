import Foundation

public struct WearableAskFrame: Codable, Equatable {
    public let id: String
    public let ft: Int
    public let nd: String
    public let ag: String
    public let rk: Int
    public let sm: String

    public init(id: String, ft: Int, nd: String, ag: String, rk: Int, sm: String) {
        self.id = id
        self.ft = ft
        self.nd = nd
        self.ag = ag
        self.rk = rk
        self.sm = sm
    }

    public var canApproveOnWrist: Bool { rk < 2 }
}

public struct WearableCompactFrame: Codable, Equatable {
    public static let maxBytes = 512

    public let v: Int
    public let ts: Int
    public let busy: Int
    public let qMin: Double?
    public let ask: WearableAskFrame?

    public static func decode(_ json: String) throws -> WearableCompactFrame {
        guard let data = json.data(using: .utf8), data.count < maxBytes else {
            throw NSError(
                domain: "MagpieWatchCore",
                code: 413,
                userInfo: [NSLocalizedDescriptionKey: "Wearable compact frame must be < 512 UTF-8 bytes"]
            )
        }
        return try JSONDecoder().decode(WearableCompactFrame.self, from: data)
    }
}
