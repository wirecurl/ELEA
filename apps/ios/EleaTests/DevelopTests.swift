import EleaEngine
import Foundation
import Metal
import Testing

@testable import Elea

/// The graphics chip against the core, which draws as the server does.
nonisolated struct DevelopTests {
    private let developer: Developer

    init() throws { developer = try Developer() }

    @Test(arguments: SampleSettings.all)
    func drawsAnEditAsTheCoreDoes(_ sample: SampleSettings) async throws {
        for isWide in [false, true] {
            let negative = Negative.of(picture: sample.needsPlaces ? .scene : .colours, isWide: isWide)
            let drawn = try await developer.picture(of: sample.scene(of: negative, by: developer))
            let gap = try Gap(between: drawn, and: negative.drawnAs(edit: sample.edit))
            #expect(gap.mean < 0.35 && gap.most <= 3, "\(sample.name)\(isWide ? " wide" : ""): \(gap)")
        }
    }
}
