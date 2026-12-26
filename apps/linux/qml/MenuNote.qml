import QtQuick
import QtQuick.Controls.Basic
import Elea

// Words in an AppMenu that are not a choice, such as why a row above cannot be. Hidden, or without any, it takes
// no room.
Item {
    id: root

    property alias text: label.text
    property alias leftPadding: label.leftPadding
    property alias topPadding: label.topPadding

    visible: text !== ""
    // Of the label as it stands: asking a wrapped text for its implicit height lays it out, which changes that again.
    height: visible ? label.height : 0

    Label {
        id: label
        width: root.width
        leftPadding: 12
        rightPadding: 12
        bottomPadding: 8
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 12
    }
}
