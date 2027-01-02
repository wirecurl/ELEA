import SwiftUI
import Testing

@testable import Elea

@MainActor
struct TabPillTests {
    private func width(of open: EditPart, in room: CGFloat) -> CGFloat {
        let pill = TabPill(places: EditPart.allCases, selected: open) { _ in }
        return UIHostingController(rootView: pill).sizeThatFits(in: CGSize(width: room, height: 200)).width
    }

    @Test(arguments: EditPart.allCases)
    func `the open tab goes without its name where there is no room for it`(_ open: EditPart) {
        let (narrow, wide) = (width(of: open, in: 290), width(of: open, in: 700))
        #expect(narrow <= 290 && wide > 290, "\(narrow) \(wide)")
    }
}
