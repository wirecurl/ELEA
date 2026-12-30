import QtQuick
import QtQuick.Window
import Elea

// Lies over the photo of an editor, whose frame begins at `corner`, and shows a part of it with one of its pixels for each
// of the screen, beside where that is, while its noise and sharpness are being set. A press on the photo puts it
// elsewhere, and one on it shows the photo as before. Nothing else lies over its picture.
Item {
    id: root

    required property PhotoEditor editor
    // Pixels of the screen for each of the photo.
    required property real scaling
    required property point corner
    // Whether the settings it is for can be changed now.
    required property bool active
    // Whether one of them is held.
    required property bool held
    // Shows the photo without what was done to it.
    property bool before: false
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion

    readonly property real ratio: root.Screen.devicePixelRatio
    // How many pixels of the screen, as these are, each of the photo has. From here on the photo itself shows enough.
    readonly property real part: root.scaling * root.ratio
    readonly property bool useful: root.active && root.part > 0 && root.part < 0.9
    readonly property bool shown: root.useful && (root.held || rest.running || photoArea.pressed || boxArea.pressed)

    // How wide it is at most, and how far from the edges and from what it enlarges.
    readonly property real most: 240
    readonly property real edge: 12
    readonly property real apart: 20
    // And from the bottom, where a note about the photo may be.
    readonly property real foot: 64
    readonly property point middle: Qt.point(root.corner.x + (close.shown.x + close.shown.width / 2) * root.scaling,
                                             root.corner.y + (close.shown.y + close.shown.height / 2) * root.scaling)
    // Beside what it enlarges, on the side with more room, and as large as leaves that uncovered.
    readonly property rect box: {
        const [left, right, top, bottom] = [root.edge, root.width - root.edge, root.edge, root.height - root.foot]
        const [x, y] = [root.middle.x, root.middle.y]
        const across = Math.max(x - left, right - x) - root.apart
        const down = Math.max(y - top, bottom - y) - root.apart
        const side = Math.max(0, Math.floor(Math.min(root.most, Math.max(across, down) / (1 + root.part / 2),
                                                     right - left, bottom - top)))
        const beyond = side * root.part / 2 + root.apart
        const away = (at, from, to) => at - from > to - at ? at - beyond - side : at + beyond
        const along = (at, from, to) => Math.min(Math.max(at - side / 2, from), to - side)
        const beside = across >= down
        return Qt.rect(root.whole(beside ? away(x, left, right) : along(x, left, right)),
                       root.whole(beside ? along(y, top, bottom) : away(y, top, bottom)), side, side)
    }
    // What there is room for of the part, in the frame.
    readonly property rect sight: {
        const [width, height] = [close.shown.width, close.shown.height].map(length => Math.min(Math.round(root.box.width * root.ratio), length))
        return Qt.rect(Math.round(close.shown.x + (close.shown.width - width) / 2),
                       Math.round(close.shown.y + (close.shown.height - height) / 2), width, height)
    }
    // Whether it shows the photo as before because it is pressed.
    readonly property bool peeking: boxArea.pressed && close.ready && !root.failed
    readonly property bool failed: close.foreign
                                   || [FullPicture.Status.Offline, FullPicture.Status.OriginalsAway, FullPicture.Status.Failed].includes(full.status)

    // On whole pixels of the screen, or it would show none as it is.
    function whole(length: real): real {
        return Math.round(length * root.ratio) / root.ratio
    }

    // Shows it for a while.
    function wake() {
        rest.restart()
    }

    // Moves what it shows by a key. Whether there is anything to move.
    function move(right: int, down: int): bool {
        if (!root.useful)
            return false
        close.move(right, down)
        root.wake()
        return true
    }

    onHeldChanged: root.wake()
    visible: opacity > 0
    opacity: root.shown ? 1 : 0
    Behavior on opacity {
        enabled: !root.reducedMotion
        NumberAnimation { duration: Theme.fast }
    }

    Timer {
        id: rest
        interval: 3000
    }

    FullPicture {
        id: full
        objectName: "magnifiedPicture"
        library: Library
        key: root.useful ? root.editor.key : -1
        unedited: true
        shape: Qt.size(root.editor.photo.width, root.editor.photo.height)
        wide: root.editor.wide
    }

    MouseArea {
        id: photoArea
        objectName: "magnifierPhoto"
        anchors.fill: parent
        enabled: root.shown
        preventStealing: true
        cursorShape: root.shown ? Qt.CrossCursor : Qt.ArrowCursor

        function put(mouse: MouseEvent) {
            close.put(Qt.point((mouse.x - root.corner.x) / root.scaling, (mouse.y - root.corner.y) / root.scaling))
            root.wake()
        }

        // The keys go on from there.
        onPressed: mouse => {
            root.forceActiveFocus(Qt.MouseFocusReason)
            photoArea.put(mouse)
        }
        onPositionChanged: mouse => photoArea.put(mouse)
    }

    component Outline: Item {
        id: line

        anchors.fill: parent

        Rectangle {
            anchors.fill: parent
            anchors.margins: -3
            color: "transparent"
            border.width: 1
            border.color: Theme.lineEdge
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: -2
            color: "transparent"
            border.width: 2
            border.color: Theme.text
        }
    }

    Item {
        objectName: "magnified"
        x: root.corner.x + root.sight.x * root.scaling
        y: root.corner.y + root.sight.y * root.scaling
        width: root.sight.width * root.scaling
        height: root.sight.height * root.scaling
        visible: width > 0

        Outline {}
    }

    Rectangle {
        id: glass
        objectName: "magnifier"
        x: root.box.x
        y: root.box.y
        width: root.box.width
        height: root.box.height
        visible: width > 0
        color: Theme.viewerBackground
        Accessible.role: Accessible.Graphic
        Accessible.name: status.text !== "" ? status.text : qsTr("Actual pixels")

        Item {
            x: root.whole((parent.width - width) / 2)
            y: root.whole((parent.height - height) / 2)
            width: root.sight.width / root.ratio
            height: root.sight.height / root.ratio
            clip: true

            Item {
                x: -root.sight.x / root.ratio
                y: -root.sight.y / root.ratio

                CloseUp {
                    id: close
                    objectName: "closeUp"
                    width: root.editor.photo.width
                    height: root.editor.photo.height
                    editor: root.editor
                    picture: full
                    side: Math.floor(root.most * root.ratio)
                    plain: root.before || boxArea.pressed
                    transform: Matrix4x4 {
                        matrix: {
                            const [map, size] = [root.editor.placing, 1 / root.ratio]
                            return Qt.matrix4x4(map.m11 * size, map.m12 * size, 0, map.m14 * size,
                                                map.m21 * size, map.m22 * size, 0, map.m24 * size,
                                                0, 0, 1, 0,
                                                map.m41, map.m42, 0, map.m44)
                        }
                    }
                }
                VignetteLayer {
                    x: root.editor.crop.x / root.ratio
                    y: root.editor.crop.y / root.ratio
                    width: root.editor.crop.width / root.ratio
                    height: root.editor.crop.height / root.ratio
                    visible: close.ready && !close.plain
                    editor: root.editor
                }
            }
        }

        Column {
            anchors.centerIn: parent
            width: parent.width - 24
            spacing: 8
            visible: root.failed || !close.ready

            AppBusyIndicator {
                anchors.horizontalCenter: parent.horizontalCenter
                width: 24
                height: 24
                visible: !root.failed
                running: visible && root.shown
            }
            AppLabel {
                id: status
                objectName: "magnifierStatus"
                width: parent.width
                text: full.status === FullPicture.Status.Offline
                      ? qsTr("The actual pixels are on your server, which can’t be reached right now")
                      : full.status === FullPicture.Status.OriginalsAway ? Library.describe(Library.Problem.OriginalsAway)
                      : root.failed ? qsTr("Actual pixels couldn’t be loaded")
                      : close.ready ? "" : qsTr("Loading full size")
                wrapMode: Text.Wrap
                horizontalAlignment: Text.AlignHCenter
                color: Theme.text
                font.pixelSize: 13
                onTextChanged: if (root.shown && root.failed) status.Accessible.announce(status.text)
            }
        }

        MouseArea {
            id: boxArea
            anchors.fill: parent
            enabled: root.shown
            preventStealing: true
            onPressedChanged: root.wake()
        }

        Outline {}
    }
}
