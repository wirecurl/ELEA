pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Draws a frame around a face or adjusts one: a click puts one down, a drag draws one, dragging the frame or its corners
// changes it, and the keyboard does all of it as well. The wheel still zooms the photo.
FocusScope {
    id: root

    // The other faces, to see who is there already; as in AssetInfo.faces.
    required property var faces
    // Where the photo is.
    required property rect photo
    // In parts of the photo; empty until a frame is drawn.
    property rect place
    property string acceptText
    // For the bar.
    required property Item blurSource
    required property Item backdrop
    property color tint
    // Room something else takes at the right.
    property real rightInset: 0

    readonly property bool drawn: root.place.width > 0
    readonly property rect frame: FaceFrames.onPhoto(root.place, root.photo)
    // How far one press of an arrow key moves the frame or its sides.
    readonly property real keyStep: 8
    readonly property real handle: 44

    signal accepted()
    signal cancelled()

    // Which corner is at the position, as Qt.Corner; -1 for none.
    function cornerAt(position: point): int {
        if (!root.drawn)
            return -1
        const [left, top] = [root.frame.x, root.frame.y]
        const [right, bottom] = [left + root.frame.width, top + root.frame.height]
        const corners = [[Qt.TopLeftCorner, left, top], [Qt.TopRightCorner, right, top],
                         [Qt.BottomLeftCorner, left, bottom], [Qt.BottomRightCorner, right, bottom]]
        let nearest = -1
        // Of a small frame more than one is in reach.
        let distance = root.handle / 2
        for (const [corner, x, y] of corners) {
            const away = Math.hypot(position.x - x, position.y - y)
            if (away < distance) {
                distance = away
                nearest = corner
            }
        }
        return nearest
    }

    function isInFrame(position: point): bool {
        return root.drawn && position.x >= root.frame.x && position.x <= root.frame.x + root.frame.width
               && position.y >= root.frame.y && position.y <= root.frame.y + root.frame.height
    }

    // Enter puts a frame down and then takes it.
    function takeOrPlace() {
        if (root.drawn) {
            root.accepted()
            return
        }
        root.place = FaceFrames.frameInMiddle(root.photo, Qt.rect(0, 0, root.width - root.rightInset, root.height))
        root.say()
    }

    function adjust(x: real, y: real, resizes: bool) {
        if (!root.drawn)
            return
        const by = Qt.point(x * root.keyStep, y * root.keyStep)
        root.place = resizes ? FaceFrames.grown(root.place, by, root.photo) : FaceFrames.moved(root.place, by, root.photo)
        root.say()
    }

    function say() {
        const percent = part => Math.round(part * 100)
        if (root.drawn)
            area.Accessible.announce(qsTr("Frame %1 % from the left, %2 % from the top, %3 % wide and %4 % high")
                                     .arg(percent(root.place.x)).arg(percent(root.place.y))
                                     .arg(percent(root.place.width)).arg(percent(root.place.height)))
    }

    focus: true
    Keys.onEscapePressed: root.cancelled()
    // Nothing else is done to the photo meanwhile, whichever part has the focus.
    Keys.onShortcutOverride: event => event.accepted = true

    MouseArea {
        id: area
        objectName: "area"

        property point from
        property rect before
        // What the press does: draw, move or a corner.
        property int corner: -1
        property bool moves: false
        property bool dragged: false
        readonly property int hoveredCorner: containsMouse && !pressed ? root.cornerAt(Qt.point(mouseX, mouseY)) : corner

        anchors.fill: parent
        anchors.rightMargin: root.rightInset
        focus: true
        hoverEnabled: true
        preventStealing: true
        cursorShape: hoveredCorner === Qt.TopLeftCorner || hoveredCorner === Qt.BottomRightCorner ? Qt.SizeFDiagCursor
                   : hoveredCorner >= 0 ? Qt.SizeBDiagCursor
                   : (pressed ? moves : root.isInFrame(Qt.point(mouseX, mouseY))) ? Qt.SizeAllCursor : Qt.CrossCursor
        Accessible.role: Accessible.Canvas
        Accessible.name: qsTr("Frame around the face")
        Accessible.description: qsTr("Enter puts a frame down and then takes it. The arrow keys move it, with Shift they change its size. Escape cancels.")

        onPressed: mouse => {
            area.forceActiveFocus()
            area.from = Qt.point(mouse.x, mouse.y)
            area.before = root.place
            area.corner = root.cornerAt(area.from)
            area.moves = area.corner < 0 && root.isInFrame(area.from)
            area.dragged = false
        }
        onPositionChanged: mouse => {
            if (!area.pressed)
                return
            const by = Qt.point(mouse.x - area.from.x, mouse.y - area.from.y)
            if (!area.dragged && Math.hypot(by.x, by.y) < Application.styleHints.startDragDistance)
                return
            area.dragged = true
            if (area.corner >= 0)
                root.place = FaceFrames.resized(area.before, area.corner, by, root.photo)
            else if (area.moves)
                root.place = FaceFrames.moved(area.before, by, root.photo)
            else
                root.place = FaceFrames.frameBetween(area.from, Qt.point(mouse.x, mouse.y), root.photo)
        }
        onReleased: {
            if (!area.dragged && !area.moves && area.corner < 0)
                root.place = FaceFrames.frameAt(area.from, root.photo)
            area.corner = -1
        }
        onCanceled: {
            root.place = area.before
            area.corner = -1
        }

        Keys.onReturnPressed: root.takeOrPlace()
        Keys.onEnterPressed: root.takeOrPlace()
        Keys.onSpacePressed: root.takeOrPlace()
        Keys.onLeftPressed: event => root.adjust(-1, 0, event.modifiers & Qt.ShiftModifier)
        Keys.onRightPressed: event => root.adjust(1, 0, event.modifiers & Qt.ShiftModifier)
        Keys.onUpPressed: event => root.adjust(0, -1, event.modifiers & Qt.ShiftModifier)
        Keys.onDownPressed: event => root.adjust(0, 1, event.modifiers & Qt.ShiftModifier)
    }

    // Everything but the frame is darkened.
    Repeater {
        model: root.drawn ? [Qt.rect(0, 0, root.width, root.frame.y),
                             Qt.rect(0, root.frame.y + root.frame.height, root.width, root.height - root.frame.y - root.frame.height),
                             Qt.rect(0, root.frame.y, root.frame.x, root.frame.height),
                             Qt.rect(root.frame.x + root.frame.width, root.frame.y, root.width - root.frame.x - root.frame.width, root.frame.height)]
                          : [Qt.rect(0, 0, root.width, root.height)]

        Rectangle {
            required property rect modelData
            x: modelData.x
            y: modelData.y
            width: Math.max(0, modelData.width)
            height: Math.max(0, modelData.height)
            color: Qt.rgba(0, 0, 0, root.drawn ? 0.5 : 0.3)
        }
    }

    Repeater {
        model: root.faces

        FaceFrame {
            id: other
            required property var modelData
            readonly property rect at: FaceFrames.onPhoto(modelData.place, root.photo)
            x: at.x
            y: at.y
            width: at.width
            height: at.height
            visible: !modelData.cutAway
            dashed: true
            opacity: 0.6
        }
    }

    FaceFrame {
        objectName: "drawnFrame"
        x: root.frame.x
        y: root.frame.y
        width: root.frame.width
        height: root.frame.height
        visible: root.drawn
        strokeWidth: 2

        Repeater {
            model: [[0, 0], [1, 0], [0, 1], [1, 1]]

            Rectangle {
                id: dot
                required property var modelData
                x: dot.modelData[0] * parent.width - width / 2
                y: dot.modelData[1] * parent.height - height / 2
                width: 12
                height: 12
                radius: 6
                color: Theme.text
                border.width: 1
                border.color: Qt.rgba(0, 0, 0, 0.4)
            }
        }
    }

    Frost {
        id: bar
        readonly property bool overFrame: root.drawn && root.frame.y + root.frame.height > root.height - 120 && root.frame.y > 120
        x: (root.width - root.rightInset - width) / 2
        y: bar.overFrame ? 24 : root.height - height - 24
        width: Math.min(row.implicitWidth + 28, root.width - root.rightInset - 32)
        height: 60
        source: root.blurSource
        backdrop: root.backdrop
        tint: root.tint

        Row {
            id: row
            anchors.verticalCenter: parent.verticalCenter
            x: 18
            spacing: 8

            Label {
                anchors.verticalCenter: parent.verticalCenter
                // Gives way to the buttons.
                width: Math.min(implicitWidth, root.width - root.rightInset - 60 - cancelButton.width - acceptButton.width - 2 * row.spacing)
                rightPadding: 8
                text: root.drawn ? qsTr("Drag the frame or its corners until it fits.") : qsTr("Click the face or draw a frame around it.")
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
                font.weight: Font.Medium
            }
            IconButton {
                id: cancelButton
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Cancel")
                fill: Theme.control
                onClicked: root.cancelled()
            }
            IconButton {
                id: acceptButton
                anchors.verticalCenter: parent.verticalCenter
                text: root.acceptText
                enabled: root.drawn
                fill: root.drawn ? Theme.accent : Theme.control
                hoverFill: Qt.lighter(fill, 1.15)
                onClicked: root.accepted()
            }
        }
    }
}
