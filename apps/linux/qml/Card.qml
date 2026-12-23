import QtQuick
import QtQuick.Controls.Basic
import Elea

// A picture with a caption below, opening what it stands for.
AbstractButton {
    id: root

    property url source
    property string caption
    property string detail
    property real pictureRatio: 1
    // A round picture, for faces.
    property bool round: false

    readonly property point centre: Qt.point(width / 2, height / 2)

    // Asks for the menu of the card, with a right click or the menu key.
    signal menuRequested(point position)

    hoverEnabled: true
    padding: 8
    Accessible.name: caption

    contentItem: Column {
        spacing: 8

        Item {
            id: frame
            width: parent.width
            height: width * root.pictureRatio

            RoundedImage {
                id: picture
                anchors.fill: parent
                radius: root.round ? width / 2 : Theme.pictureRadius
                source: root.source
                sourceSize: Qt.size(480, 480)
            }

            Rectangle {
                anchors.fill: parent
                radius: picture.radius
                color: "#ffffff"
                opacity: root.down ? 0.16 : root.hovered ? 0.08 : 0
                border.width: root.visualFocus ? 3 : 0
                border.color: Theme.accent
                Behavior on opacity { NumberAnimation { duration: 120 } }
            }
        }

        Label {
            width: parent.width
            horizontalAlignment: root.round ? Text.AlignHCenter : Text.AlignLeft
            text: root.caption
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.DemiBold
        }

        Label {
            width: parent.width
            horizontalAlignment: root.round ? Text.AlignHCenter : Text.AlignLeft
            text: root.detail
            visible: text !== ""
            elide: Text.ElideRight
            color: Theme.secondaryText
            font.pixelSize: 12
        }
    }

    background: null

    // Qt asks for the menu key itself, at a place outside the card.
    Keys.onPressed: event => {
        event.accepted = event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)
        if (event.accepted)
            root.menuRequested(root.centre)
    }

    ContextMenu.onRequested: position => root.menuRequested(root.contains(position) ? position : root.centre)
}
