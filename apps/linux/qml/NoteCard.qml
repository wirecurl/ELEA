import QtQuick
import QtQuick.Controls.Basic
import Elea

// Something to know, set apart from what it is about.
Rectangle {
    id: root

    required property string title
    required property string text

    implicitHeight: texts.implicitHeight + 28
    radius: 14
    color: Theme.control

    Column {
        id: texts
        x: 16
        y: 14
        width: parent.width - 32
        spacing: 4

        Label {
            width: parent.width
            text: root.title
            wrapMode: Text.Wrap
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.DemiBold
        }
        Label {
            width: parent.width
            text: root.text
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 13
        }
    }
}
