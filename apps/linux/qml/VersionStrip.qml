pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// What a photo can show as small pictures, to look at one after the other, and what can be done with them.
Frost {
    id: root

    required property PhotoVersions versions
    property real maximumWidth: 720
    // Whether others see what is chosen.
    property bool shared: false

    // The one that is looked at is to show everywhere.
    signal chosen(string name)
    signal told(string text)
    // Undo is what Library.restoreVersion() takes.
    signal dropped(string text, string undo)
    signal closed()

    function takeFocus() {
        tiles.follow()
        tiles.forceActiveFocus(Qt.TabFocusReason)
    }

    // To the next one or the one before.
    function step(by: int) {
        root.versions.pick(root.versions.picked + by)
    }

    // What can be done with the one that is looked at.
    function openMenu() {
        const tile = tiles.currentItem as Tile
        if (tile !== null)
            tile.openMenu(Qt.point(tile.width / 2, tile.height / 2))
    }

    // Keeps what the photo shows, which is seen meanwhile.
    function askName() {
        root.versions.pick(root.versions.unnamed)
        keepDialog.name = root.versions.suggestedName()
        keepDialog.open()
    }

    function drop(name: string) {
        const undo = root.versions.drop(name)
        if (undo !== undefined)
            root.dropped(qsTr("“%1” is no longer a version. It stays in the history.").arg(name), undo)
    }

    component Tile: AbstractButton {
        id: tile

        required property int index
        required property string name
        // By the user.
        required property bool named
        required property var picture
        // Whether the photo shows as this.
        required property bool shown
        // Whether it is looked at.
        required property bool picked
        readonly property bool unnamed: tile.index === root.versions.unnamed

        function openMenu(at: point) {
            if (!tile.named && !tile.unnamed)
                return
            versionMenu.version = tile.named ? tile.name : ""
            versionMenu.popup(tile, at.x, at.y)
        }

        objectName: "version" + tile.index
        implicitWidth: 88
        implicitHeight: 104
        padding: 4
        hoverEnabled: true
        // The one before gives the focus up only once the next has it.
        focusPolicy: tile.picked || tile.activeFocus ? Qt.StrongFocus : Qt.NoFocus
        Accessible.name: tile.shown && !tile.unnamed ? qsTr("%1, shown everywhere").arg(tile.name) : tile.name
        Accessible.checkable: true
        Accessible.checked: tile.picked
        ToolTip.text: tile.name
        ToolTip.visible: tile.hovered && label.truncated
        ToolTip.delay: 700
        onClicked: root.versions.pick(tile.index)
        ContextMenu.onRequested: position => {
            root.versions.pick(tile.index)
            tile.openMenu(position)
        }

        background: Rectangle {
            radius: 12
            color: tile.hovered ? Theme.controlHover : "transparent"
        }
        contentItem: Item {
            Rectangle {
                id: ground
                width: parent.width
                height: 56
                radius: 10
                color: Theme.control
                opacity: tile.picked || tile.hovered ? 1 : 0.7
                Behavior on opacity { NumberAnimation { duration: Theme.fast } }

                StylePicture {
                    anchors.fill: parent
                    radius: parent.radius
                    image: tile.picture
                }
            }
            Rectangle {
                anchors.fill: ground
                visible: tile.picked
                radius: ground.radius
                color: "transparent"
                border.width: tile.visualFocus ? 3 : 2
                border.color: Theme.accent
            }
            Rectangle {
                anchors.right: ground.right
                anchors.bottom: ground.bottom
                anchors.margins: 5
                visible: tile.shown
                width: 18
                height: 18
                radius: 9
                color: Theme.accent

                Image {
                    anchors.centerIn: parent
                    source: Theme.icon("check")
                    sourceSize: Qt.size(12, 12)
                }
            }
            AppLabel {
                id: label
                anchors.top: ground.bottom
                anchors.topMargin: 5
                width: parent.width
                text: tile.name
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                color: tile.picked ? Theme.text : Theme.secondaryText
                font.pixelSize: 12
                font.weight: tile.picked ? Font.Medium : Font.Normal
            }
        }
    }

    width: Math.min(root.maximumWidth, Math.max(380, tiles.contentWidth + 20))
    height: column.implicitHeight + 16
    radius: 22
    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("Versions")

    // What it covers of the photo is not to be zoomed or dragged.
    MouseArea {
        anchors.fill: parent
        // Where it takes the right one, no menu is asked for.
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        onWheel: {}
    }

    ColumnLayout {
        id: column
        x: 10
        y: 8
        width: parent.width - 20
        spacing: 4

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 6
            Layout.preferredHeight: 40
            spacing: 4

            AppLabel {
                Layout.fillWidth: true
                text: qsTr("Versions")
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.DemiBold
                Accessible.role: Accessible.Heading
            }
            MainButton {
                objectName: "showVersion"
                implicitHeight: 36
                visible: root.versions.choosable
                text: qsTr("Show this one")
                onClicked: {
                    // It goes once that is done, and the focus with it.
                    root.takeFocus()
                    root.chosen((tiles.currentItem as Tile)?.name ?? "")
                }
            }
            IconButton {
                objectName: "keepVersion"
                visible: root.versions.unnamed >= 0
                iconName: "plus"
                tip: qsTr("Keep as version")
                onClicked: root.askName()
            }
            IconButton {
                objectName: "closeVersions"
                iconName: "close"
                tip: qsTr("Close the versions")
                onClicked: root.closed()
            }
        }
        ListView {
            id: tiles

            function follow() {
                tiles.currentIndex = root.versions.picked
                tiles.positionViewAtIndex(tiles.currentIndex, ListView.Contain)
            }

            objectName: "versionTiles"
            Layout.fillWidth: true
            Layout.preferredHeight: 104
            orientation: ListView.Horizontal
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            // The arrow keys pick, which has the current one follow.
            keyNavigationEnabled: false
            highlightMoveDuration: 0
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Versions")
            model: root.versions
            delegate: Tile {}

            Connections {
                target: root.versions
                function onListed() { tiles.follow() }
            }
        }
        AppLabel {
            objectName: "sharedVersions"
            Layout.fillWidth: true
            Layout.bottomMargin: 4
            visible: root.shared
            text: qsTr("The choice is for everyone in the shared library.")
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.secondaryText
            font.pixelSize: 12
        }
    }

    AppMenu {
        id: versionMenu
        objectName: "versionMenu"

        // Empty for what is none.
        property string version

        AppMenuItem {
            objectName: "keepItem"
            visible: versionMenu.version === ""
            iconName: "bookmark-plus"
            text: qsTr("Keep as version")
            onTriggered: root.askName()
        }
        AppMenuItem {
            objectName: "renameItem"
            visible: versionMenu.version !== ""
            iconName: "pencil"
            text: qsTr("Rename")
            onTriggered: {
                renameDialog.name = versionMenu.version
                renameDialog.open()
            }
        }
        AppMenuItem {
            objectName: "dropItem"
            visible: versionMenu.version !== ""
            iconName: "bookmark-minus"
            text: qsTr("Don’t keep")
            onTriggered: root.drop(versionMenu.version)
        }
    }

    VersionDialog {
        id: keepDialog
        objectName: "keepVersionDialog"
        versions: root.versions
        title: qsTr("Keep as version")
        acceptText: qsTr("Keep")
        onChosen: name => {
            if (root.versions.keep(name))
                root.told(qsTr("Kept as “%1”.").arg(name))
        }
    }

    VersionDialog {
        id: renameDialog
        objectName: "renameVersionDialog"
        versions: root.versions
        renaming: true
        title: qsTr("Rename version")
        acceptText: qsTr("Rename")
        onChosen: name => {
            if (name !== renameDialog.name)
                root.versions.rename(renameDialog.name, name)
        }
    }
}
