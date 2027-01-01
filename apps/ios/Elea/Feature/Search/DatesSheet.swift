import SwiftUI

/// Asks for the first and the last day, either of which may be left open.
struct DatesSheet: View {
    let onChoose: (Date?, Date?) -> Void

    @State private var from: Date?
    @State private var to: Date?
    @Environment(\.dismiss) private var dismiss

    init(from: Date?, to: Date?, onChoose: @escaping (Date?, Date?) -> Void) {
        _from = State(initialValue: from)
        _to = State(initialValue: to)
        self.onChoose = onChoose
    }

    var body: some View {
        let today = Date.clockToday
        SheetPage(title: .searchDates) {
            Segments {
                DayRow(title: .searchDatesFirst, day: $from, first: to ?? today, range: .distantPast...(to ?? .distantFuture))
                DayRow(
                    title: .searchDatesLast,
                    day: $to,
                    first: max(from ?? today, today),
                    range: (from ?? .distantPast)...(.distantFuture)
                )
            }
        } footer: {
            ActionButton(title: .searchShow) {
                onChoose(from, to)
                dismiss()
            }
        }
        // The days are those a clock showed, wherever that was.
        .environment(\.calendar, .clock)
        .environment(\.timeZone, .gmt)
    }
}

private struct DayRow: View {
    let title: LocalizedStringResource
    @Binding var day: Date?
    /// What it begins with.
    let first: Date
    let range: ClosedRange<Date>

    var body: some View {
        VStack(spacing: 0) {
            SwitchRow(icon: .lucideCalendar, title: Text(title), isOn: day != nil) { day = $0 ? first : nil }
            if let day {
                DatePicker(selection: Binding(get: { day }, set: { self.day = $0 }), in: range, displayedComponents: .date) { Text(title) }
                    .labelsHidden()
                    .tint(Palette.accent)
                    .frame(maxWidth: .infinity, alignment: .trailing)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
            }
        }
    }
}

extension Date {
    /// The day the clock of this device shows.
    static var clockToday: Date {
        let now = Date.now
        return Calendar.clock.startOfDay(for: now.addingTimeInterval(TimeInterval(TimeZone.current.secondsFromGMT(for: now))))
    }
}
