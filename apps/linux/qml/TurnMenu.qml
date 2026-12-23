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

    AppMenuItem {
        text: qsTr("Turn left")
        hint: root.leftKey
        onTriggered: root.chosen(3)
    }
    AppMenuItem {
        text: qsTr("Turn right")
        hint: root.rightKey
        onTriggered: root.chosen(1)
    }
}
