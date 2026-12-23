pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// What a correction will make of the values it changes. One without an `after` yet keeps the room for it.
Rectangle {
    id: root

    // [{term, before, after}]
    required property var outcomes

    implicitHeight: column.implicitHeight + 24
    radius: 12
    color: Theme.control

    ColumnLayout {
        id: column
        x: 14
        y: 12
        width: parent.width - 28
        spacing: 8

        Repeater {
            model: root.outcomes

            ColumnLayout {
                id: outcome
                required property var modelData
                Layout.fillWidth: true
                spacing: 2

                Label {
                    text: outcome.modelData.term
                    color: Theme.secondaryText
                    font.pixelSize: 12
                    font.weight: Font.DemiBold
                }
                Label {
                    Layout.fillWidth: true
                    text: outcome.modelData.before
                    wrapMode: Text.Wrap
                    color: Theme.secondaryText
                    font.pixelSize: 13
                }
                Label {
                    Layout.fillWidth: true
                    opacity: outcome.modelData.after !== "" ? 1 : 0
                    text: "→ " + outcome.modelData.after
                    wrapMode: Text.Wrap
                    color: Theme.text
                    font.pixelSize: 14
                    font.weight: Font.Medium
                    Accessible.name: qsTr("becomes %1").arg(outcome.modelData.after)
                }
            }
        }
    }
}
