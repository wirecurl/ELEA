pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.impl
import Elea

// One photo of a comparison with its number and marks, at the spot all of them show.
FocusScope {
    id: root

    required property Comparison comparison
    // Its key; untyped, as QML has no type for the 64-bit keys.
    required property var photo
    required property int number
    // How many bytes its picture may take on the graphics card.
    required property real budget
    property bool animated: true
    readonly property int place: root.comparison.shown.indexOf(root.photo)
    readonly property bool focused: root.comparison.focused === root.photo
    // A reload is when the count changes, so reading it ties what is told of the photo to one.
    readonly property int asset: root.comparison.count > 0 ? root.comparison.indexOfKey(root.photo) : -1
    readonly property real aspect: root.comparison.count > 0 ? root.comparison.aspectRatio(root.asset) : 1.5
    readonly property bool favorite: root.comparison.count > 0 && root.comparison.isFavorite(root.asset)
    readonly property int stars: root.comparison.count > 0 ? root.comparison.stars(root.asset) : 0
    property bool onElea: Library.backend === Library.Backend.Elea
    // How far to zoom in for each of its pixels to be one of the screen.
    readonly property real closeUp: {
        const pixels = root.comparison.count > 0 ? root.comparison.pixels(root.asset) : Qt.size(0, 0)
        const fit = root.comparison.placed(root.aspect, 1, Qt.point(0.5, 0.5), Qt.size(root.width, root.height)).width * root.Screen.devicePixelRatio
        return pixels.width > 0 && fit > 0 ? Math.max(2, pixels.width / fit) : 2.5
    }
    // Whether there are more pixels to see than the preview has. They stay until all of the photo shows again.
    readonly property bool lacking: root.onElea && root.visible && root.comparison.zoom > 1 && small.status !== FullPicture.Status.Loading
                                    && root.asset >= 0 && !root.comparison.isAlbumOnly(root.asset)
                                    && area.width * root.Screen.devicePixelRatio > small.pixels.width * 1.05
    property bool magnified: false
    readonly property bool hasRoom: root.comparison.full.includes(root.photo)
    onLackingChanged: if (root.lacking) root.magnified = true
    // What there is to say about its picture.
    readonly property string note: {
        const smaller = small.pixels.width > 0
        switch (small.status) {
        case FullPicture.Status.Offline:
            return smaller ? qsTr("Your server can’t be reached right now. This is a small picture that is kept here.")
                           : qsTr("Your server can’t be reached right now, and no picture of this photo is kept here.")
        case FullPicture.Status.OriginalsAway:
        case FullPicture.Status.Failed:
            return smaller ? qsTr("The photo couldn’t be loaded. This is a small picture that is kept here.") : qsTr("The photo couldn’t be loaded.")
        }
        return !root.magnified ? "" : root.hasRoom ? detail.note
               : qsTr("Preview: These are too many large photos at once. Choose this one to see it in full size.")
    }
    // Whether the menu of the view is about it.
    property bool menuShown: false
    property string takeOutKey

    signal menuRequested(point position)
    signal zoomToggled(point position)

    function showMenu() {
        root.menuRequested(Qt.point(actions.x, actions.y + actions.height + 6))
    }

    // Once it was laid out, so that a photo that comes back does not fly in from where it was before.
    property bool arrived: false

    visible: root.place >= 0
    onVisibleChanged: {
        root.arrived = false
        if (root.visible)
            Qt.callLater(() => { root.arrived = true })
    }
    Component.onCompleted: Qt.callLater(() => { root.arrived = true })
    clip: true
    Accessible.role: Accessible.ListItem
    Accessible.name: [qsTr("Photo %L1").arg(root.number), root.asset >= 0 ? root.comparison.longDateText(root.asset) : "",
                      root.asset >= 0 ? root.comparison.timeText(root.asset) : "", root.favorite ? qsTr("Favorite") : "",
                      root.stars > 0 ? qsTr("%Ln star(s)", "", root.stars) : "", root.note].filter(part => part !== "").join(", ")
    Accessible.focusable: true
    Accessible.focused: root.activeFocus
    Accessible.selected: root.focused

    component Glide: Behavior {
        enabled: root.animated && root.arrived
        NumberAnimation { duration: Theme.slow; easing.type: Easing.OutCubic }
    }
    Glide on x {}
    Glide on y {}
    Glide on width {}
    Glide on height {}

    FullPicture {
        id: small
        library: Library
        key: root.asset >= 0 ? root.photo : -1
        version: root.comparison.count > 0 ? Library.imageSource(root.photo, "full") : ""
        preview: true
        scalable: true
    }

    DetailPicture {
        id: detail
        key: root.magnified && root.hasRoom && root.visible ? root.photo : -1
        version: small.version
        shape: Qt.size(root.aspect, 1)
    }

    Connections {
        target: root.comparison
        function onViewChanged() {
            if (root.comparison.zoom === 1)
                root.magnified = false
        }
    }

    Item {
        id: area
        readonly property rect placed: root.comparison.placed(root.aspect, root.comparison.zoom, root.comparison.centre, Qt.size(root.width, root.height))
        x: area.placed.x
        y: area.placed.y
        width: area.placed.width
        height: area.placed.height

        Image {
            anchors.fill: parent
            source: root.comparison.count > 0 ? Library.imageSource(root.photo, "first") : ""
            asynchronous: true
            retainWhileLoading: true
            fillMode: Image.PreserveAspectCrop
        }

        PictureLayer {
            objectName: "layer"
            anchors.fill: parent
            picture: detail.status === FullPicture.Status.Ready ? detail : small
            budget: root.budget
            seen: Qt.rect(-area.x, -area.y, root.width, root.height)
        }
    }

    HoverHandler {
        id: hover
    }

    WheelHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        onWheel: event => {
            const delta = event.pixelDelta.y !== 0 ? event.pixelDelta.y / 240 : event.angleDelta.y / 600
            root.comparison.zoomBy(Math.exp(delta), point.position, root.aspect)
        }
    }

    PinchHandler {
        id: pinch
        target: null
        property real last: 1
        onActiveChanged: pinch.last = 1
        onActiveScaleChanged: {
            root.comparison.zoomBy(pinch.activeScale / pinch.last, pinch.centroid.position, root.aspect)
            pinch.last = pinch.activeScale
        }
    }

    DragHandler {
        id: drag
        target: null
        onActiveChanged: if (drag.active) root.comparison.focusOn(root.photo)
        onTranslationChanged: delta => {
            if (drag.active)
                root.comparison.moveBy(Qt.point(delta.x, delta.y), root.aspect)
        }
    }

    TapHandler {
        onTapped: root.comparison.focusOn(root.photo)
        onDoubleTapped: point => root.zoomToggled(point.position)
    }

    TapHandler {
        acceptedButtons: Qt.RightButton
        onTapped: point => {
            root.comparison.focusOn(root.photo)
            root.menuRequested(point.position)
        }
    }

    Rectangle {
        anchors.fill: parent
        visible: root.focused
        color: "transparent"
        border.width: 2
        border.color: Theme.accent
    }

    Rectangle {
        x: 10
        y: 10
        width: marks.implicitWidth + 20
        height: 26
        radius: height / 2
        color: Qt.rgba(0, 0, 0, 0.6)

        Row {
            id: marks
            anchors.centerIn: parent
            spacing: 6

            AppLabel {
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("%L1").arg(root.number)
                color: Theme.text
                font.pixelSize: 13
                font.weight: Font.DemiBold
            }
            IconImage {
                anchors.verticalCenter: parent.verticalCenter
                visible: root.favorite
                source: Theme.icon("heart")
                sourceSize: Qt.size(14, 14)
                color: Theme.favorite
            }
            Stars {
                anchors.verticalCenter: parent.verticalCenter
                visible: root.stars > 0
                stars: root.stars
            }
        }
    }

    Row {
        id: actions
        anchors.right: parent.right
        anchors.rightMargin: 8
        y: 8
        spacing: 4
        opacity: hover.hovered || root.focused || root.menuShown ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }

        IconButton {
            objectName: "moreButton"
            height: 34
            iconName: "more"
            fill: Qt.rgba(0, 0, 0, 0.6)
            hoverFill: Qt.rgba(0.2, 0.2, 0.2, 0.8)
            tip: qsTr("More")
            onClicked: {
                root.comparison.focusOn(root.photo)
                root.showMenu()
            }
        }
        IconButton {
            objectName: "takeOutButton"
            height: 34
            enabled: root.comparison.shown.length > 1
            iconName: "close"
            fill: Qt.rgba(0, 0, 0, 0.6)
            hoverFill: Qt.rgba(0.2, 0.2, 0.2, 0.8)
            tip: enabled ? qsTr("Take out of the comparison (%1)").arg(root.takeOutKey) : qsTr("The last photo stays.")
            onClicked: root.comparison.takeOut(root.photo)
        }
    }

    PictureNote {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 12
        maximumWidth: root.width - 24
        text: root.visible ? root.note : ""
        busy: root.magnified && detail.loads
    }
}
