pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The albums the user may add photos to, all but the one they are shown from.
AppMenu {
    id: root

    property string excluded
    signal chosen(string id)

    readonly property bool creates: Library.backend === Library.Backend.Elea
    readonly property NameDialog nameDialog: NameDialog {
        title: qsTr("New album")
        acceptText: qsTr("Create and add")
        onChosen: name => {
            const id = Library.createAlbum(name)
            if (id !== "")
                root.chosen(id)
        }
    }

    title: qsTr("Add to Album")
    iconName: "album"

    AppMenuItem {
        visible: root.creates
        iconName: "plus"
        text: qsTr("New album…")
        onTriggered: root.nameDialog.open()
    }
    AppMenuSeparator {
        visible: root.creates
    }
    Instantiator {
        id: albums
        model: Library.albums.filter(album => album.takesPhotos && album.id !== root.excluded)
        delegate: AppMenuItem {
            id: album
            required property var modelData
            iconName: "album"
            text: album.modelData.name
            onTriggered: root.chosen(album.modelData.id)
        }
        onObjectAdded: (index, object) => root.insertItem(index + 2, object as MenuItem)
        onObjectRemoved: (index, object) => root.removeItem(object as MenuItem)
    }
    AppMenuItem {
        enabled: false
        visible: albums.count === 0
        text: qsTr("No albums yet")
    }
}
