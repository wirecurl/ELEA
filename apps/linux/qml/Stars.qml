import QtQuick
import Elea

// So many stars, to look at.
Row {
    id: root

    required property int stars

    spacing: 2
    Accessible.role: Accessible.StaticText
    Accessible.name: qsTr("%Ln star(s)", "", root.stars)

    Repeater {
        model: root.stars

        Image {
            sourceSize: Qt.size(15, 15)
            source: Theme.icon("star-filled")
        }
    }
}
