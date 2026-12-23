pragma ComponentBehavior: Bound
import QtQuick
import Elea

// The crop over a photo, which is as large as the frame of the editor times `scaling`. The crop is dragged, and so are
// its sides and corners; by keyboard the crop and each side take the arrow keys.
Item {
    id: root

    required property PhotoEditor editor
    required property real scaling
    // How far an arrow key goes, in parts of the photo, and with Shift.
    readonly property real step: 0.01
    readonly property real longStep: 0.1
    readonly property real reach: 40

    function percent(part: real): int {
        return Math.round(part * 100)
    }

    // Where the sides are, in parts of the photo.
    function sideText(sideX: int, sideY: int): string {
        const [crop, frame] = [root.editor.crop, root.editor.frame]
        const at = sideX !== 0 ? (crop.x + (sideX > 0 ? crop.width : 0)) / frame.width
                               : (crop.y + (sideY > 0 ? crop.height : 0)) / frame.height
        return qsTr("%1 %").arg(root.percent(at))
    }

    function positionText(): string {
        const [crop, frame] = [root.editor.crop, root.editor.frame]
        return qsTr("%1 % from the left, %2 % from the top").arg(root.percent(crop.x / frame.width))
                                                               .arg(root.percent(crop.y / frame.height))
    }

    // The crop, or the side or corner of it at `sideX` and `sideY`, as PhotoEditor.drag() has them.
    component Grip: MouseArea {
        id: grip

        property int sideX: 0
        property int sideY: 0
        readonly property bool corner: grip.sideX !== 0 && grip.sideY !== 0
        property point from

        function move(x: real, y: real, far: bool) {
            const step = far ? root.longStep : root.step
            root.editor.grab()
            root.editor.drag(grip.sideX, grip.sideY, x * step * root.editor.frame.width, y * step * root.editor.frame.height)
            root.editor.settle()
            grip.Accessible.announce(grip.sideX === 0 && grip.sideY === 0 ? root.positionText()
                                                                          : root.sideText(grip.sideX, grip.sideY))
        }

        // The sides do by keyboard what the corners do with a pointer.
        activeFocusOnTab: !grip.corner
        preventStealing: true
        Accessible.role: Accessible.Grip
        Accessible.ignored: grip.corner

        onPressed: mouse => {
            if (!grip.corner)
                grip.forceActiveFocus(Qt.MouseFocusReason)
            grip.from = grip.mapToItem(root, mouse.x, mouse.y)
            root.editor.grab()
        }
        // From where it went down, so what the pointer lost at an edge comes back with it.
        onPositionChanged: mouse => {
            const at = grip.mapToItem(root, mouse.x, mouse.y)
            root.editor.drag(grip.sideX, grip.sideY, (at.x - grip.from.x) / root.scaling, (at.y - grip.from.y) / root.scaling)
        }
        onReleased: root.editor.settle()
        onCanceled: root.editor.settle()

        Keys.onLeftPressed: event => grip.move(-1, 0, event.modifiers & Qt.ShiftModifier)
        Keys.onRightPressed: event => grip.move(1, 0, event.modifiers & Qt.ShiftModifier)
        Keys.onUpPressed: event => grip.move(0, -1, event.modifiers & Qt.ShiftModifier)
        Keys.onDownPressed: event => grip.move(0, 1, event.modifiers & Qt.ShiftModifier)
    }

    // Everything but the crop is darkened, also what a straightened photo has outside the frame.
    Repeater {
        readonly property real far: 10000
        model: [Qt.rect(-far, -far, 2 * far, far + crop.y),
                Qt.rect(-far, crop.y + crop.height, 2 * far, far),
                Qt.rect(-far, crop.y, far + crop.x, crop.height),
                Qt.rect(crop.x + crop.width, crop.y, far, crop.height)]

        Rectangle {
            required property rect modelData
            x: modelData.x
            y: modelData.y
            width: modelData.width
            height: modelData.height
            color: Qt.rgba(0.02, 0.02, 0.024, 0.68)
        }
    }

    Item {
        id: crop
        objectName: "crop"
        x: root.editor.crop.x * root.scaling
        y: root.editor.crop.y * root.scaling
        width: root.editor.crop.width * root.scaling
        height: root.editor.crop.height * root.scaling

        Repeater {
            model: [1 / 3, 2 / 3]

            Item {
                id: third
                required property real modelData
                anchors.fill: parent

                Rectangle {
                    x: third.modelData * parent.width
                    width: 1
                    height: parent.height
                    color: Qt.rgba(1, 1, 1, 0.35)
                }
                Rectangle {
                    y: third.modelData * parent.height
                    width: parent.width
                    height: 1
                    color: Qt.rgba(1, 1, 1, 0.35)
                }
            }
        }

        Grip {
            id: whole
            objectName: "cropArea"
            anchors.fill: parent
            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
            Accessible.name: qsTr("Crop")
            Accessible.description: qsTr("The arrow keys move it, with Shift further. %1").arg(root.positionText())
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: -border.width
            color: "transparent"
            border.width: whole.activeFocus ? 2 : 1
            border.color: whole.activeFocus ? Theme.accent : Theme.text
        }

        Repeater {
            model: [
                { side: "left", x: -1, y: 0, label: qsTr("Left side of the crop") },
                { side: "top", x: 0, y: -1, label: qsTr("Top side of the crop") },
                { side: "right", x: 1, y: 0, label: qsTr("Right side of the crop") },
                { side: "bottom", x: 0, y: 1, label: qsTr("Bottom side of the crop") }
            ]

            Grip {
                id: side
                required property var modelData
                readonly property bool upright: sideX !== 0
                objectName: modelData.side + "Side"
                sideX: modelData.x
                sideY: modelData.y
                x: (sideX + 1) / 2 * crop.width - width / 2
                y: (sideY + 1) / 2 * crop.height - height / 2
                width: upright ? root.reach : Math.max(0, crop.width - root.reach)
                height: upright ? Math.max(0, crop.height - root.reach) : root.reach
                cursorShape: upright ? Qt.SizeHorCursor : Qt.SizeVerCursor
                Accessible.name: modelData.label
                Accessible.description: root.sideText(sideX, sideY)

                Rectangle {
                    anchors.centerIn: parent
                    width: side.upright ? 5 : 34
                    height: side.upright ? 34 : 5
                    radius: 2.5
                    color: side.activeFocus ? Theme.accent : Theme.text
                    border.width: 1
                    border.color: Qt.rgba(0, 0, 0, 0.35)
                }
            }
        }

        Repeater {
            model: [[-1, -1], [1, -1], [-1, 1], [1, 1]]

            Grip {
                id: corner
                required property var modelData
                objectName: (sideY < 0 ? "top" : "bottom") + (sideX < 0 ? "Left" : "Right") + "Corner"
                sideX: modelData[0]
                sideY: modelData[1]
                x: (sideX + 1) / 2 * crop.width - width / 2
                y: (sideY + 1) / 2 * crop.height - height / 2
                width: root.reach
                height: root.reach
                cursorShape: sideX === sideY ? Qt.SizeFDiagCursor : Qt.SizeBDiagCursor

                Rectangle {
                    x: parent.width / 2 - (corner.sideX < 0 ? 3 : width - 3)
                    y: parent.height / 2 - (corner.sideY < 0 ? 3 : height - 3)
                    width: 18
                    height: 4
                    color: Theme.text
                }
                Rectangle {
                    x: parent.width / 2 - (corner.sideX < 0 ? 3 : width - 3)
                    y: parent.height / 2 - (corner.sideY < 0 ? 3 : height - 3)
                    width: 4
                    height: 18
                    color: Theme.text
                }
            }
        }
    }
}
