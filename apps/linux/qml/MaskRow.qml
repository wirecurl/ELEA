import QtQuick
import QtQuick.Controls.impl
import Elea

// A mask in the list of them, or a shape of one, which stands further in.
IconButton {
    id: root

    property bool chosen: false
    property bool nested: false
    // What is to be said beside its name.
    property string note

    implicitHeight: 34
    leftPadding: root.nested ? 26 : 10
    rightPadding: 10
    fill: root.chosen ? Theme.controlPressed : "transparent"
    Accessible.role: Accessible.RadioButton
    Accessible.name: root.note !== "" ? root.text + ", " + root.note : root.text
    Accessible.checkable: true
    Accessible.checked: root.chosen

    contentItem: Item {
        implicitHeight: words.implicitHeight

        IconImage {
            id: picture
            anchors.verticalCenter: parent.verticalCenter
            source: root.icon.source
            sourceSize: Qt.size(18, 18)
            color: root.nested ? Theme.secondaryText : Theme.text
        }
        AppLabel {
            id: words
            anchors.left: picture.right
            anchors.leftMargin: 10
            anchors.right: aside.left
            anchors.rightMargin: aside.text !== "" ? 10 : 0
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            font.pixelSize: 14
            font.weight: root.nested ? Font.Normal : Font.Medium
            color: Theme.text
            elide: Text.ElideRight
        }
        AppLabel {
            id: aside
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: root.note
            font.pixelSize: 12
            color: Theme.secondaryText
        }
    }
}
