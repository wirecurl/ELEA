import EleaEngine
import SwiftUI

/// Asks how to keep light and colour as a preset.
struct PresetSheet: View {
    /// What the preset is listed under.
    private enum Place: Hashable {
        case none
        case group(String)
        case new
    }

    private static let longest = 100

    let desk: EditDesk
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var place = Place.none
    @State private var group = ""
    @State private var isWhole = false
    @State private var isSaving = false
    @State private var problem: Problem?

    var body: some View {
        SheetPage(title: .presetSaveTitle) {
            SheetText(.presetSaveDescription)
            field(.name, $name)
            Segments {
                ChoiceRow(icon: .lucideLayers, title: Text(.presetGroup), options: places, chosen: $place)
                let needsAll = !desk.hasMoreThanExposure
                SwitchRow(
                    icon: .lucideSunMoon,
                    title: Text(.presetWithExposure),
                    detail: Text(.presetWithExposureHint),
                    isOn: isWhole || needsAll
                ) {
                    isWhole = $0
                }
                .disabled(needsAll)
            }
            if place == .new { field(.presetGroupName, $group) }
            if let problem { ProblemText(problem.onKeeping) }
        } footer: {
            ActionButton(title: .save, isBusy: isSaving, action: save).disabled(!isReady)
        }
        .disabled(isSaving)
        .interactiveDismissDisabled(isSaving)
    }

    private func field(_ label: LocalizedStringResource, _ text: Binding<String>) -> some View {
        let isTooLong = text.wrappedValue.named.count > Self.longest
        return FormField(label: label, problem: isTooLong ? String(localized: .nameTooLong) : nil) {
            TextField(text: text) { Text(label) }.textInputAutocapitalization(.sentences).submitLabel(.done)
        }
    }

    private var places: [(value: Place, label: Text)] {
        let groups = LookShelf.shelves(of: desk.looks.offers).compactMap { shelf in
            if case .group(let name) = shelf.id { name } else { nil }
        }
        return [(.none, Text(.presetGroupNone))] + groups.map { (.group($0), Text(verbatim: $0)) } + [(.new, Text(.presetGroupNew))]
    }

    private var isReady: Bool {
        let names = [name.named] + (place == .new ? [group.named] : [])
        return names.allSatisfy { !$0.isEmpty && $0.count <= Self.longest }
    }

    private func save() {
        let under: String? =
            switch place {
            case .none: nil
            case .group(let group): group
            case .new: group.named
            }
        problem = nil
        isSaving = true
        Task {
            do throws(Problem) {
                try await desk.createPreset(name.named, in: under, isWhole: isWhole || !desk.hasMoreThanExposure)
                dismiss()
            } catch {
                problem = error
            }
            isSaving = false
        }
    }
}

private extension String {
    var named: String { trimmingCharacters(in: .whitespacesAndNewlines) }
}

private extension Problem {
    var onKeeping: String {
        switch self {
        case .Unreachable, .UnreachableNearby: String(localized: .presetOffline)
        default: message
        }
    }
}
