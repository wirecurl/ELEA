pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Corrects when photos were taken: one time for all, a shift that keeps their distances, or the time zone alone.
AppDialog {
    id: root

    required property Corrections corrections
    // Why the last try failed; empty while nothing did.
    property string failure
    readonly property bool single: times.count === 1
    readonly property bool ready: times.status === CaptureTimes.Ready

    // Untyped: QML has no type for the 64-bit keys.
    function ask(keys: var) {
        direction.currentIndex = 0
        days.value = 0
        hours.value = 0
        minutes.value = 0
        times.ask(keys)
        root.open()
    }

    title: qsTr("Adjust date and time")
    acceptText: qsTr("Save")
    acceptable: times.ready && !root.busy
    waits: true
    busy: root.corrections.busy
    onApplied: root.corrections.correctTime(times)

    CaptureTimes {
        id: times
        objectName: "times"
        library: Library
    }

    component Caption: Label {
        color: Theme.secondaryText
        font.pixelSize: 12
        font.weight: Font.DemiBold
    }

    component Note: Label {
        Layout.fillWidth: true
        visible: text !== ""
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    component Amount: ColumnLayout {
        id: amount
        property string label
        property alias value: box.value
        property alias to: box.to
        Layout.fillWidth: true
        Layout.preferredWidth: 1
        spacing: 6

        Caption { text: amount.label }
        SpinBox {
            id: box
            font.pixelSize: 14
            Layout.fillWidth: true
            editable: true
            textFromValue: value => String(value)
            valueFromText: text => parseInt(text, 10)
            Accessible.name: amount.label
            onValueModified: root.shift()
        }
    }

    function shift() {
        const sign = Number(direction.currentValue)
        times.shift = sign * ((days.value * 24 + hours.value) * 60 + minutes.value) * 60
    }

    contentItem: ColumnLayout {
        spacing: 14

        Label {
            Layout.fillWidth: true
            Layout.preferredWidth: 460
            text: root.single ? qsTr("Set when this was taken, as the clock read there. The file itself stays as it is.")
                              : qsTr("Change when %Ln item(s) were taken. The files themselves stay as they are.", "", times.count)
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
        }

        BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: running
            running: times.status === CaptureTimes.Asking
        }

        SegmentedControl {
            visible: root.ready && !root.single && times.undated < times.count
            options: [
                { value: CaptureTimes.Shift, label: qsTr("Shift") },
                { value: CaptureTimes.Set, label: qsTr("Set") },
                { value: CaptureTimes.Offset, label: qsTr("Time zone") }
            ]
            current: times.mode
            onChosen: value => times.mode = value
        }

        Note {
            visible: root.ready && !root.single
            text: times.mode === CaptureTimes.Shift ? qsTr("For a camera whose clock was wrong. The time between the items stays the same.")
                  : times.mode === CaptureTimes.Set ? qsTr("All items get this one time, so nothing tells their order any more.")
                  : qsTr("For a camera that was abroad. The clock times stay; only the time zone changes.")
        }

        RowLayout {
            visible: root.ready && times.mode === CaptureTimes.Set
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 6

                Caption { text: qsTr("Date") }
                IconButton {
                    id: dayButton
                    objectName: "day"
                    Layout.fillWidth: true
                    fill: Theme.control
                    text: times.day !== "" ? times.dayText : qsTr("Choose a date…")
                    Accessible.name: qsTr("Date") + ": " + text
                    onClicked: dayPopup.open()

                    Popup {
                        id: dayPopup
                        y: dayButton.height + 4
                        padding: 16
                        modal: false
                        focus: true
                        onAboutToShow: {
                            if (times.day === "")
                                times.day = Qt.formatDate(new Date(), Qt.ISODate)
                            picker.chooseIso(times.day)
                        }
                        background: Rectangle {
                            radius: 14
                            color: Theme.surface
                            border.width: 1
                            border.color: Theme.surfaceBorder
                        }
                        contentItem: DayPicker {
                            id: picker
                            focus: true
                            onIsoDateChanged: if (dayPopup.visible) times.day = picker.isoDate
                        }
                    }
                }
            }

            ColumnLayout {
                Layout.preferredWidth: 150
                Layout.fillWidth: false
                spacing: 6

                Caption { text: qsTr("Time") }
                TextField {
                    id: time
                    objectName: "time"
                    Layout.fillWidth: true
                    font.pixelSize: 14
                    maximumLength: 20
                    text: times.time
                    Accessible.name: qsTr("Time")
                    onTextEdited: times.time = text
                    onEditingFinished: times.time = times.readable()
                    onAccepted: if (root.acceptable) root.applied()
                }
            }
        }

        Note {
            visible: root.ready && times.mode === CaptureTimes.Set && !times.timeValid
            text: qsTr("Enter a time such as %1.").arg(new Date(2000, 0, 1, 14, 5).toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
            color: Theme.danger
        }

        RowLayout {
            visible: root.ready && times.mode === CaptureTimes.Shift
            spacing: 12

            ColumnLayout {
                Layout.fillWidth: true
                Layout.preferredWidth: 1
                spacing: 6

                Caption { text: qsTr("Direction") }
                ComboBox {
                    id: direction
                    font.pixelSize: 14
                    Layout.fillWidth: true
                    textRole: "label"
                    valueRole: "value"
                    model: [
                        { value: 1, label: qsTr("Later") },
                        { value: -1, label: qsTr("Earlier") }
                    ]
                    Accessible.name: qsTr("Direction")
                    onActivated: root.shift()
                }
            }
            // More days than any capture time can move.
            Amount { id: days; objectName: "days"; label: qsTr("Days"); to: 99999 }
            Amount { id: hours; objectName: "hours"; label: qsTr("Hours"); to: 23 }
            Amount { id: minutes; objectName: "minutes"; label: qsTr("Minutes"); to: 59 }
        }

        ColumnLayout {
            visible: root.ready && times.mode !== CaptureTimes.Shift
            spacing: 6

            Caption { text: qsTr("Time zone") }
            ComboBox {
                id: zone
                font.pixelSize: 14
                objectName: "zone"
                // Set together with a time, the zone may stay unknown.
                readonly property var choices: (times.mode === CaptureTimes.Set ? [{ value: null, label: qsTr("Unknown") }] : [])
                                               .concat(times.offsets)
                Layout.fillWidth: true
                textRole: "label"
                valueRole: "value"
                model: zone.choices
                displayText: currentIndex >= 0 ? currentText : qsTr("Choose a time zone…")
                currentIndex: zone.choices.findIndex(choice => choice.value === (times.offset ?? null))
                Accessible.name: qsTr("Time zone")
                onActivated: index => {
                    times.offset = zone.choices[index].value
                    // Choosing replaced the binding.
                    currentIndex = Qt.binding(() => zone.choices.findIndex(choice => choice.value === (times.offset ?? null)))
                }
            }
        }

        Note {
            visible: root.ready && !root.single && times.mode !== CaptureTimes.Set && times.undated > 0
            text: qsTr("%Ln item(s) without a capture time are left out. You can set one for them.", "", times.undated)
        }

        BeforeAfter {
            Layout.fillWidth: true
            visible: outcomes.length > 0
            outcomes: {
                const terms = times.outcomes.length > 1 ? [qsTr("First"), qsTr("Last")] : [qsTr("Before and after")]
                return times.outcomes.map((outcome, index) => ({ term: terms[index], before: outcome.before, after: outcome.after }))
            }
        }

        Note {
            visible: times.implausible
            text: Library.describe(Library.Problem.ImplausibleTime)
            color: Theme.danger
        }

        RowLayout {
            visible: root.ready && (!root.single || times.corrected !== "")
            spacing: 12

            Note { text: times.corrected }
            IconButton {
                enabled: !root.busy
                fill: Theme.control
                text: root.single ? qsTr("Use the file's value") : qsTr("Use the times in the files")
                onClicked: root.corrections.resetTime(times.keys())
            }
        }

        Note {
            text: root.failure !== "" ? root.failure
                  : times.status === CaptureTimes.Failed ? Library.describeLive(times.problem) : ""
            color: Theme.danger
            Accessible.role: Accessible.AlertMessage
        }
    }
}
