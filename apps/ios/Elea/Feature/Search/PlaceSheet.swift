import EleaEngine
import SwiftUI

/// Asks where the photos were taken.
struct PlaceSheet: View {
    let session: Session
    let library: LibraryPart
    let chosen: SearchPlace?
    let onChoose: (SearchPlace?) -> Void

    @State private var places: [SearchPlace]?
    @State private var sought = ""
    @State private var problem: Problem?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SheetPage(title: .searchPlace) {
            if let places {
                if places.isEmpty { SheetText(.searchPlaceNone) }
                ChoiceField(label: .searchPlaceFind, count: places.count, text: $sought)
                if sought.isBlank, chosen != nil || !places.isEmpty {
                    Segments { CheckRow(title: Text(.searchPlaceAny), isChosen: chosen == nil) { choose(nil) } }
                }
                let matching = places.filter { $0.place.isCalled(sought) }
                LazySegments(items: matching, id: \.id) { place in
                    CheckRow(title: Text(verbatim: place.place.name()), detail: detail(of: place), isChosen: place.id == chosen?.id) {
                        choose(place)
                    }
                }
                if matching.isEmpty, !places.isEmpty { SheetText(.searchPlaceNotFound) }
            }
            if let problem { ProblemText(problem.message) }
        } footer: {
        }
        .task {
            do throws(Problem) { places = try await session.places(in: library) } catch { problem = error }
        }
    }

    private func choose(_ place: SearchPlace?) {
        onChoose(place)
        dismiss()
    }

    private func detail(of place: SearchPlace) -> Text {
        let parts = [place.place.surroundings(), String(localized: .photoCount(Int(place.count)))]
        return Text(verbatim: parts.compactMap(\.self).joined(separator: " · "))
    }
}

extension PhotoPlace {
    /// Whether what is `sought` is in its name, its region or its country, by what either language calls them.
    func isCalled(_ sought: String) -> Bool {
        [Locale(identifier: "en"), Locale(identifier: "de")].contains { locale in
            sought.isFound(in: [name(in: locale), surroundings(in: locale)].compactMap(\.self).joined(separator: ", "))
        }
    }
}
