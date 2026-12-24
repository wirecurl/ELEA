import QtQuick
import Elea

// What can be done with a whole album.
AppMenu {
    id: root

    required property AlbumActions actions
    // As in Library.albums.
    property var album: null

    AppMenuItem {
        text: root.album?.own === true ? qsTr("Share…") : qsTr("Who is in it…")
        onTriggered: root.actions.askSharing(root.album)
    }
    AppMenuItem {
        visible: root.album?.own === false
        text: qsTr("Leave album…")
        onTriggered: root.actions.askLeave(root.album)
    }
}
