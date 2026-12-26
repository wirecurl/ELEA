pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// A titled row of cards that wraps, below notes on them; hidden without any of either.
Column {
    id: root

    required property string title
    property alias model: repeater.model
    default property alias delegate: repeater.delegate
    property list<string> notes

    visible: repeater.count > 0 || root.notes.length > 0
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

    Repeater {
        model: root.notes

        Label {
            required property string modelData
            x: 8
            width: root.width - 16
            wrapMode: Text.Wrap
            text: modelData
            color: Theme.secondaryText
            font.pixelSize: 14
        }
    }

    Flow {
        width: parent.width

        Repeater {
            id: repeater
        }
    }
}
