pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Several photos beside each other on the whole page, zoomed and moved together, to choose the best of them. Taking one
// out only makes room for the others.
FocusScope {
    id: root

    // Whether the keys are for it.
    property bool current: true
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion
    // What the pictures may take on the graphics card, however many there are.
    readonly property real graphicsMemory: 512 * 1024 * 1024
    readonly property alias photos: compared
    property bool keepsTrash: Library.keepsTrash
    // What of those taken out may go to the trash; what only an album shows is not the user's.
    readonly property var deletable: !root.keepsTrash || Library.readOnly ? []
                                     : compared.out.filter(key => !compared.isAlbumOnly(compared.indexOfKey(key)))
    readonly property real focusedAspect: compared.count > 0 ? compared.aspectRatio(compared.indexOfKey(compared.focused)) : 1.5
    readonly property bool focusedOwned: compared.count > 0 && compared.focused >= 0
                                         && !compared.isAlbumOnly(compared.indexOfKey(compared.focused))

    signal closed()
    signal told(string text)
    // These are in the trash now.
    signal trashed(var keys)
    // As StarKeys tells it.
    signal relabelled(int count, string stars, string undo)
    // The stars and keywords of a photo are to be changed. Untyped, as QML has no type for the 64-bit keys.
    signal labelsRequested(var key)

    // Whether there are enough photos. Untyped for the same reason.
    function start(assets: Assets, keys, from): bool {
        const enough = compared.start(assets, keys, from)
        root.focusPane()
        return enough
    }

    function focusedPane(): ComparisonPane {
        for (let i = 0; i < panes.count; ++i) {
            const pane = panes.itemAt(i) as ComparisonPane
            if (pane?.focused)
                return pane
        }
        return null
    }

    function focusPane() {
        root.focusedPane()?.forceActiveFocus()
    }

    // It stays at a button the user went to.
    function followFocus() {
        if (stage.activeFocus)
            root.focusPane()
    }

    // Beyond the last control Tab would go on in the page below.
    function keepFocus() {
        if (!root.current || root.activeFocus)
            return
        for (let item = root.Window.activeFocusItem; item !== null; item = item.parent) {
            if (item === root.Overlay.overlay)
                return
        }
        root.focusPane()
    }

    // To the pixels of a photo at a point of its pane, or back to all of the photos.
    function toggleZoom(pane = root.focusedPane(), at = Qt.point(compared.pane.width / 2, compared.pane.height / 2)) {
        if (compared.zoom > 1)
            compared.fit()
        else if (pane !== null)
            compared.zoomBy(pane.closeUp, at, pane.aspect)
    }

    function zoomBy(factor: real) {
        compared.zoomBy(factor, Qt.point(compared.pane.width / 2, compared.pane.height / 2), root.focusedAspect)
    }

    function toggleFavorite() {
        if (!root.focusedOwned)
            root.told(qsTr("Only photos and videos in your libraries can be favorites."))
        else if (Library.readOnly)
            root.told(qsTr("This account is read-only."))
        else
            Library.setFavorite([compared.focused], !compared.isFavorite(compared.indexOfKey(compared.focused)))
    }

    // What was taken out only goes to the trash if the user says so.
    function finish() {
        if (root.deletable.length > 0) {
            takenOutDialog.shared = Library.whereabouts(root.deletable).shared
            takenOutDialog.open()
            return
        }
        if (compared.out.length > 0)
            root.told(qsTr("What you took out stays where it is."))
        root.closed()
    }

    onActiveFocusChanged: Qt.callLater(root.keepFocus)

    opacity: root.reducedMotion ? 1 : 0
    NumberAnimation on opacity { running: !root.reducedMotion; to: 1; duration: Theme.fast }

    Comparison {
        id: compared
        gap: 4
        room: Qt.size(stage.width, stage.height)
        onChanged: Qt.callLater(root.followFocus)
        onLost: count => {
            root.told(qsTr("%Ln photo(s) are no longer there.", "", count))
            if (compared.shown.length === 0)
                root.closed()
        }
    }

    StarKeys {
        active: root.current && Library.tellsLabels
        blocked: Library.readOnly ? qsTr("This account is read-only.")
                 : !root.focusedOwned ? qsTr("Only photos and videos in your libraries can get stars.") : ""
        keys: () => [compared.focused]
        onTold: text => root.told(text)
        onRelabelled: (count, stars, undo) => root.relabelled(count, stars, undo)
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.viewerBackground
    }
    // Nothing reaches the page below.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        hoverEnabled: true
        onWheel: wheel => { wheel.accepted = true }
    }

    Item {
        id: header
        width: parent.width
        height: 60

        IconButton {
            id: closeButton
            objectName: "closeComparison"
            anchors.left: parent.left
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            iconName: "close"
            tip: qsTr("Close (%1)").arg(closeKey.nativeText)
            onClicked: root.closed()
        }
        AppLabel {
            objectName: "comparisonTitle"
            anchors.left: closeButton.right
            anchors.leftMargin: 8
            anchors.right: keepButton.left
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("Comparing %Ln photo(s)", "", compared.shown.length)
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 17
            font.weight: Font.DemiBold
            onTextChanged: if (root.current) Accessible.announce(text)
        }
        MainButton {
            id: keepButton
            objectName: "keepThese"
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 40
            text: qsTr("Keep these")
            onClicked: root.finish()
        }
    }

    FocusScope {
        id: stage
        objectName: "comparisonStage"
        anchors.top: header.bottom
        anchors.bottom: footer.top
        x: 4
        width: parent.width - 8
        focus: true
        Accessible.role: Accessible.List
        Accessible.name: qsTr("Photos in comparison")

        Repeater {
            id: panes
            model: compared.keys

            ComparisonPane {
                id: pane
                required property var modelData
                required property int index
                // Those of a row that is not full are in the middle of it.
                readonly property int row: Math.floor(Math.max(0, pane.place) / compared.columns)
                readonly property int inRow: Math.min(compared.columns, compared.shown.length - pane.row * compared.columns)
                readonly property int rows: Math.ceil(compared.shown.length / compared.columns)

                objectName: "pane" + pane.number
                comparison: root.photos
                photo: pane.modelData
                number: pane.index + 1
                budget: root.graphicsMemory / Math.max(1, compared.keys.length)
                animated: !root.reducedMotion
                takeOutKey: outKey.nativeText
                menuShown: menu.visible && pane.focused
                x: Math.round((stage.width - pane.inRow * (compared.pane.width + compared.gap) + compared.gap) / 2)
                   + Math.max(0, pane.place) % compared.columns * (compared.pane.width + compared.gap)
                y: Math.round((stage.height - pane.rows * (compared.pane.height + compared.gap) + compared.gap) / 2)
                   + pane.row * (compared.pane.height + compared.gap)
                width: compared.pane.width
                height: compared.pane.height
                onMenuRequested: position => menu.popup(pane, position)
                onZoomToggled: position => root.toggleZoom(pane, position)
            }
        }
    }

    AppMenu {
        id: menu
        objectName: "comparisonMenu"
        // The photo that had the keys before may be taken out.
        onClosed: Qt.callLater(root.focusPane)
        // For the longest row in German with its key.
        width: 330

        AppMenuItem {
            objectName: "takeOutItem"
            enabled: compared.shown.length > 1
            iconName: "close"
            text: enabled ? qsTr("Take out of the comparison") : qsTr("The last photo stays.")
            hint: enabled ? outKey.nativeText : ""
            onTriggered: compared.takeOut(compared.focused)
        }
        AppMenuItem {
            visible: root.focusedOwned
            enabled: !Library.readOnly
            iconName: "heart"
            text: compared.count > 0 && compared.isFavorite(compared.indexOfKey(compared.focused)) ? qsTr("Unfavorite") : qsTr("Favorite")
            hint: favoriteKey.nativeText
            onTriggered: root.toggleFavorite()
        }
        AppMenuItem {
            visible: root.focusedOwned && Library.tellsLabels
            enabled: !Library.readOnly
            iconName: "star"
            text: qsTr("Stars and keywords…")
            onTriggered: root.labelsRequested(compared.focused)
        }
    }

    TakenOutDialog {
        id: takenOutDialog
        objectName: "takenOutDialog"
        keys: root.deletable
        foreign: compared.out.length - root.deletable.length
        onOtherwise: {
            takenOutDialog.close()
            root.closed()
        }
        onAccepted: {
            const keys = root.deletable
            if (!Library.trash(keys))
                return
            root.trashed(keys)
            root.closed()
        }
    }

    Item {
        id: footer
        anchors.bottom: parent.bottom
        width: parent.width
        height: compared.out.length > 0 ? 64 : 4

        AppLabel {
            id: outLabel
            anchors.left: parent.left
            anchors.leftMargin: 20
            anchors.verticalCenter: parent.verticalCenter
            visible: compared.out.length > 0
            text: qsTr("%Ln taken out", "", compared.out.length)
            color: Theme.secondaryText
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        ListView {
            id: outList
            objectName: "takenOut"
            anchors.left: outLabel.right
            anchors.leftMargin: 14
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 48
            visible: compared.out.length > 0
            orientation: ListView.Horizontal
            spacing: 6
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: compared.out
            Accessible.role: Accessible.List
            Accessible.name: outLabel.text

            delegate: AbstractButton {
                id: taken
                required property var modelData
                readonly property int number: compared.keys.indexOf(taken.modelData) + 1

                objectName: "bringBack" + taken.number
                width: 48
                height: 48
                hoverEnabled: true
                focusPolicy: Qt.TabFocus
                Accessible.name: qsTr("Bring photo %L1 back").arg(taken.number)
                ToolTip.text: Accessible.name
                ToolTip.visible: hovered
                ToolTip.delay: 700
                onClicked: compared.bringBack(taken.modelData)

                contentItem: Item {
                    RoundedImage {
                        anchors.fill: parent
                        radius: 10
                        placeholder: compared.averageColor(compared.indexOfKey(taken.modelData))
                        source: compared.count > 0 ? Library.imageSource(taken.modelData, "small") : ""
                        sourceSize: Qt.size(96, 96)
                        opacity: taken.hovered || taken.visualFocus ? 1 : 0.7
                        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
                    }
                    Rectangle {
                        anchors.fill: parent
                        visible: taken.visualFocus
                        radius: 10
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.accent
                    }
                    Rectangle {
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.margins: 3
                        width: Math.max(height, numberLabel.implicitWidth + 8)
                        height: 16
                        radius: 5
                        color: Qt.rgba(0, 0, 0, 0.65)

                        AppLabel {
                            id: numberLabel
                            anchors.centerIn: parent
                            text: qsTr("%L1").arg(taken.number)
                            color: Theme.text
                            font.pixelSize: 11
                            font.weight: Font.DemiBold
                        }
                    }
                }
            }
        }
    }

    component Key: Shortcut {
        enabled: root.current
    }

    Key { id: closeKey; sequences: [StandardKey.Cancel]; onActivated: root.closed() }
    Key { sequence: "Left"; onActivated: compared.step(-1, 0) }
    Key { sequence: "Right"; onActivated: compared.step(1, 0) }
    Key { sequence: "Up"; onActivated: compared.step(0, -1) }
    Key { sequence: "Down"; onActivated: compared.step(0, 1) }
    Key {
        id: outKey
        sequence: "X"
        autoRepeat: false
        onActivated: {
            if (compared.shown.length > 1)
                compared.takeOut(compared.focused)
            else
                root.told(qsTr("The last photo stays."))
        }
    }
    Key {
        sequence: "Shift+X"
        autoRepeat: false
        onActivated: {
            if (compared.out.length > 0)
                compared.bringBack(compared.out[compared.out.length - 1])
        }
    }
    Key { id: favoriteKey; sequence: "."; autoRepeat: false; onActivated: root.toggleFavorite() }
    Key { sequence: "Z"; autoRepeat: false; onActivated: root.toggleZoom() }
    Key { sequences: ["+", "=", StandardKey.ZoomIn]; onActivated: root.zoomBy(2) }
    Key { sequences: ["-", StandardKey.ZoomOut]; onActivated: root.zoomBy(0.5) }
    Key {
        sequences: ["Menu", "Shift+F10"]
        onActivated: root.focusedPane()?.showMenu()
    }
}
