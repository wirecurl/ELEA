pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The albums, below shortcuts to the parts of the library every account has.
CollectionPage {
    id: root

    readonly property var utilities: [
        { scope: Assets.Favorites, icon: "heart", label: qsTr("Favorites") },
        { scope: Assets.Collection, id: "videos", icon: "video", label: qsTr("Videos") },
        { scope: Assets.Collection, id: "recentlyAdded", icon: "clock", label: qsTr("Recently Added") },
        { scope: Assets.Archive, icon: "archive", label: qsTr("Archive") },
        { scope: Assets.Trash, icon: "trash", label: qsTr("Trash") }
    ]

    title: qsTr("Albums")
    subtitle: qsTr("%Ln album(s)", "", Library.albums.length)
    model: Library.albums
    emptyText: newButton.visible ? qsTr("Albums you create and those others share with you will appear here.") : ""
    captionHeight: 66 + 18 * Math.max(0, ...Library.albums.map(album => album.about.length))

    AlbumActions {
        id: albumActions
        onTold: text => root.told(text, "")
        onCreated: (id, name) => root.opened(Assets.Album, id, name)
    }

    tools: IconButton {
        id: newButton
        visible: Library.backend === Library.Backend.Elea
        iconName: "plus"
        tip: qsTr("New album")
        ToolTip.visible: hovered && !newMenu.visible
        onClicked: newMenu.open()

        AppMenu {
            id: newMenu
            x: newButton.width - width
            y: newButton.height + 6

            AppMenuItem {
                iconName: "plus"
                text: qsTr("New album…")
                onTriggered: albumActions.askName()
            }
            AppMenuItem {
                iconName: "zap"
                text: qsTr("New smart album…")
                onTriggered: albumActions.askSmart()
            }
        }
    }

    emptyAction: MainButton {
        visible: newButton.visible
        text: qsTr("New album…")
        onClicked: albumActions.askName()
    }

    AlbumActionsMenu {
        id: menu
        actions: albumActions
    }

    header: Flow {
        width: GridView.view.width
        leftPadding: 8
        rightPadding: 8
        bottomPadding: 24
        spacing: 12

        Repeater {
            model: root.utilities

            LeadingText {
                id: utility
                required property var modelData
                height: 40
                font.pixelSize: 14
                color: Theme.text
                iconName: utility.modelData.icon
                text: utility.modelData.label
                onClicked: root.opened(utility.modelData.scope, utility.modelData.id ?? "", utility.modelData.label)
            }
        }
    }

    delegate: Card {
        id: album
        required property var modelData
        width: GridView.view.cellWidth
        source: Library.imageSource(album.modelData.cover, "large")
        caption: album.modelData.name
        detail: {
            const parts = [qsTr("%Ln item(s)", "", album.modelData.count)]
            if (album.modelData.end !== undefined)
                parts.push(album.modelData.end.toLocaleDateString(Qt.locale(), "MMMM yyyy"))
            return parts.join("  ·  ")
        }
        mark: album.modelData.smart ? "zap" : ""
        markText: album.modelData.smart ? qsTr("Smart album") : ""
        notes: album.modelData.about
        onClicked: root.opened(Assets.Album, album.modelData.id, album.modelData.name)
        onMenuRequested: position => {
            if (Library.backend !== Library.Backend.Elea)
                return
            menu.album = album.modelData
            menu.popup(album, position)
        }
    }
}
