import XCTest
@testable import MagpieWatchCore

final class MagpieWatchCoreTests: XCTestCase {
    func testDecodesCompactFrameAndEnforcesCircuitBreaker() throws {
        let json = #"{"v":1,"ts":1700000100,"busy":2,"qMin":48,"ask":{"id":"ask_1","ft":4,"nd":"Mac-M4","ag":"codex","rk":3,"sm":"rm -rf dist"}}"#
        let frame = try WearableCompactFrame.decode(json)
        XCTAssertEqual(frame.v, 1)
        XCTAssertEqual(frame.busy, 2)
        XCTAssertEqual(frame.ask?.canApproveOnWrist, false)
    }

    func testRejectsOversizedPayload() {
        let huge = String(repeating: "a", count: 600)
        XCTAssertThrowsError(try WearableCompactFrame.decode(huge))
    }
}
