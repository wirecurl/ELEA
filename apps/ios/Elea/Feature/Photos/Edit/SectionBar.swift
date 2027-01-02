import EleaEngine
import SwiftUI

/// What the controls of a section can be about.
struct SectionChoice<Value: Hashable> {
    let value: Value
    let name: LocalizedStringResource
    var mark: Color?
}

/// What the controls of a section are about now, and the way to set all of it back.
struct SectionBar<Value: Hashable>: View {
    let desk: EditDesk
    let section: EditSection
    let choices: [SectionChoice<Value>]
    @Binding var chosen: Value
    var tool: ToolSwitch?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 0) {
            ScrollViewReader { row in
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(choices, id: \.value) { choice in
                            Chip(icon: nil, mark: choice.mark, text: Text(choice.name), isSet: choice.value == chosen) {
                                chosen = choice.value
                            }
                        }
                    }
                }
                .contentMargins(.horizontal, Metrics.titleMargin, for: .scrollContent)
                .scrollIndicators(.hidden)
                .onAppear { row.scrollTo(chosen) }
                .onChange(of: chosen) { withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) { row.scrollTo(chosen) } }
            }
            tool
            IconAction(icon: .lucideRotateCcw, name: .editNeutral(String(localized: section.name))) { desk.reset(section) }
                .disabled(!desk.changedSections.contains(section))
                .padding(.trailing, 8)
        }
    }
}
