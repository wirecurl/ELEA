import QtQuick
import QtQuick.Controls.Basic
import Elea

// Shows a day and chooses another from a calendar.
IconButton {
    id: root

    // What the day says.
    required property string label
    // As an ISO date, empty for none.
    required property string day

    signal chosen(string day)

    fill: Theme.control
    Accessible.name: root.label + ": " + root.text
    onClicked: popup.open()

    Popup {
        id: popup
        y: root.height + 4
        margins: 8
        padding: 16
        focus: true
        onAboutToShow: {
            // What it opens on is chosen already.
            if (root.day === "")
                root.chosen(Qt.formatDate(new Date(), Qt.ISODate))
            picker.chooseIso(root.day)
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
            onIsoDateChanged: if (popup.visible) root.chosen(picker.isoDate)
        }
    }
}
