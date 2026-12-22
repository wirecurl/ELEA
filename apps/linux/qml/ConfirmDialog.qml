import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks before something that cannot be taken back.
Dialog {
    id: root

    property string text
    property string acceptText
    // For deleting for good.
    property bool destructive: false

    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    padding: 24
    topPadding: 14
    bottomPadding: 8

    Overlay.modal: Rectangle {
        color: Qt.rgba(0, 0, 0, 0.45)
    }

    background: Rectangle {
        radius: 18
        color: Theme.surface
        border.width: 1
        border.color: Theme.surfaceBorder
    }

    header: Label {
        leftPadding: 24
        rightPadding: 24
        topPadding: 22
        text: root.title
        color: Theme.text
        font.pixelSize: 18
        font.weight: Font.Bold
    }

    Label {
        width: 380
        wrapMode: Text.Wrap
        text: root.text
        color: Theme.secondaryText
        font.pixelSize: 14
    }

    footer: DialogButtonBox {
        alignment: Qt.AlignRight
        spacing: 8
        leftPadding: 24
        rightPadding: 24
        bottomPadding: 20
        background: null

        IconButton {
            text: qsTr("Cancel")
            fill: Theme.control
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
        IconButton {
            text: root.acceptText
            fill: root.destructive ? Theme.danger : Theme.accent
            hoverFill: Qt.lighter(fill, 1.15)
            DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
        }
    }
}
