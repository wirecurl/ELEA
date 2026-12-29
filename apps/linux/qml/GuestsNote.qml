import QtQuick
import Elea

// What to know of a link through which guests add photos.
Column {
    id: root

    // Whether the server lets nobody add.
    required property bool refused
    // Whether guests add, if they are let.
    required property bool adds

    width: parent ? parent.width : 0
    visible: root.refused || root.adds
    spacing: 6

    Paragraph {
        visible: root.refused
        text: qsTr("Guests can’t add photos on this server. An administrator can allow it in the browser.")
        font.pixelSize: 13
    }
    Paragraph {
        visible: root.adds
        text: qsTr("What guests send waits for you in the browser or in the app on your phone. You can’t look at it on this computer yet.")
        font.pixelSize: 13
    }
}
