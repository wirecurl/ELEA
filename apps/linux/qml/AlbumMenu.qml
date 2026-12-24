pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The albums the user may add photos to, all but the one they are shown from.
AppMenu {
    id: root

    property string excluded
    signal chosen(string id)

    title: qsTr("Add to Album")

    Instantiator {
        model: Library.albums.filter(album => album.takesPhotos && album.id !== root.excluded)
        delegate: AppMenuItem {
            id: album
            required property var modelData
            text: album.modelData.name
            onTriggered: root.chosen(album.modelData.id)
        }
        onObjectAdded: (index, object) => root.insertItem(index, object as MenuItem)
        onObjectRemoved: (index, object) => root.removeItem(object as MenuItem)
    }
    AppMenuItem {
        enabled: false
        visible: root.count === 1
        text: qsTr("No albums yet")
    }
}
