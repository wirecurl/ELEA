import SwiftUI
import Testing

@testable import Elea

@MainActor
struct TabPillTests {
    private func width(of open: EditPart, in room: CGFloat) -> CGFloat {
        let pill = TabPill(places: EditPart.allCases, selected: open) { _ in }
        return UIHostingController(rootView: pill).sizeThatFits(in: CGSize(width: room, height: 200)).width
    }

    /// A small iPhone that shows all in large has 320 points.
    @Test(arguments: EditPart.allCases)
    func `the open tab goes without its name where there is no room for it`(_ open: EditPart) {
        let (narrow, wide) = (width(of: open, in: 300), width(of: open, in: 700))
        #expect(narrow <= 300 && wide > 300, "\(narrow) \(wide)")
    }

    @Test func `beside something the tabs stand below each other, all as wide as an icon`() {
        let rail = TabPill(places: EditPart.allCases, selected: .colour, isRail: true) { _ in }
        let size = UIHostingController(rootView: rail).sizeThatFits(in: CGSize(width: 400, height: 400))
        #expect(size.width <= FullScreenSide.rail && size.height > 4 * size.width && size.height < 300, "\(size)")
    }
}
