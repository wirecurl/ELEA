import QtQuick
import QtQuick.Controls.Basic
import Elea

// A titled row of cards that wraps; hidden without any.
Column {
    id: root

    required property string title
    property alias model: repeater.model
    default property alias delegate: repeater.delegate

    visible: repeater.count > 0
    spacing: 4

    Label {
        x: 8
        width: parent.width - 16
        text: root.title
        elide: Text.ElideRight
        color: Theme.text
        font.pixelSize: 18
        font.weight: Font.Bold
    }

    Flow {
        width: parent.width

        Repeater {
            id: repeater
        }
    }
}
