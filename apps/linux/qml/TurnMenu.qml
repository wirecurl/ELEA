import QtQuick
import Elea

// Turns photos by a quarter.
AppMenu {
    id: root

    // The keys that do the same.
    property string leftKey
    property string rightKey

    // Clockwise by quarters.
    signal chosen(int quarters)

    title: qsTr("Turn")
    iconName: "turn-right"

    AppMenuItem {
        iconName: "turn-left"
        text: qsTr("Turn left")
        hint: root.leftKey
        onTriggered: root.chosen(3)
    }
    AppMenuItem {
        iconName: "turn-right"
        text: qsTr("Turn right")
        hint: root.rightKey
        onTriggered: root.chosen(1)
    }
}
