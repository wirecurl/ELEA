pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes
import Elea

// The shape of the chosen mask over a photo, whose frame is as large as this. It is dragged by its lines and its handles,
// which take the arrow keys as well.
Item {
    id: root

    required property PhotoEditor editor
    required property MaskTool tool
    required property real scaling
    // How far around what the crop leaves the pointer is followed.
    required property real margin
    readonly property bool round: root.tool.kind === MaskTool.Kind.Circle
    // How far an arrow key goes, in parts of the photo, and with Shift.
    readonly property real step: 0.01
    readonly property real longStep: 0.1
    readonly property int turnStep: 1
    readonly property int longTurnStep: 15
    // How close to a line it is taken, and how far from a circle the handle is that turns it.
    readonly property real reach: 12
    readonly property real gap: 32
    // In the order of MaskTool.grips.
    readonly property list<var> handles: root.round
        ? [{ grip: MaskTool.Grip.Whole, label: qsTr("Move the mask") },
           { grip: MaskTool.Grip.Width, label: qsTr("Left side of the circle") },
           { grip: MaskTool.Grip.Width, label: qsTr("Right side of the circle") },
           { grip: MaskTool.Grip.Height, label: qsTr("Lower side of the circle") },
           { grip: MaskTool.Grip.Turn, label: qsTr("Turn the circle") }]
        : [{ grip: MaskTool.Grip.Whole, label: qsTr("Move the mask") },
           { grip: MaskTool.Grip.From, label: qsTr("From here on it fades") },
           { grip: MaskTool.Grip.To, label: qsTr("Up to here it fades") }]

    // The points of a line from one to before another, on the screen.
    function line(from: int, to: int): list<point> {
        return root.tool.lines.slice(from, to).map(point => Qt.point(point.x * root.scaling, point.y * root.scaling))
    }

    // Where a handle is, on the screen.
    function place(index: int): point {
        const grip = root.tool.grips[index]
        if (grip === undefined)
            return Qt.point(0, 0)
        const at = Qt.point(grip.x * root.scaling, grip.y * root.scaling)
        if (root.handles[index]?.grip !== MaskTool.Grip.Turn)
            return at
        const middle = root.tool.grips[0]
        const [x, y] = [at.x - middle.x * root.scaling, at.y - middle.y * root.scaling]
        const further = root.gap / Math.max(1, Math.hypot(x, y))
        return Qt.point(at.x + x * further, at.y + y * further)
    }

    // Leads from a point here to the frame.
    function inFrame(at: point): point {
        return Qt.point(at.x / root.scaling, at.y / root.scaling)
    }

    // White on dark, which shows on any photo.
    component Line: Shape {
        id: shape

        property list<point> points
        property bool dashed: false

        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            strokeWidth: 3
            strokeColor: Theme.lineEdge
            fillColor: "transparent"
            PathPolyline { path: shape.points }
        }
        ShapePath {
            strokeWidth: 1.5
            strokeColor: Theme.text
            strokeStyle: shape.dashed ? ShapePath.DashLine : ShapePath.SolidLine
            dashPattern: [4, 3]
            fillColor: "transparent"
            PathPolyline { path: shape.points }
        }
    }

    MouseArea {
        id: body
        objectName: "maskBody"

        property int hovered: MaskTool.Grip.None

        function at(mouse: MouseEvent): point {
            return root.inFrame(body.mapToItem(root, mouse.x, mouse.y))
        }

        x: root.editor.crop.x * root.scaling - root.margin
        y: root.editor.crop.y * root.scaling - root.margin
        width: root.editor.crop.width * root.scaling + 2 * root.margin
        height: root.editor.crop.height * root.scaling + 2 * root.margin
        hoverEnabled: true
        preventStealing: true
        cursorShape: body.hovered === MaskTool.Grip.None ? Qt.ArrowCursor : Qt.SizeAllCursor
        onPressed: mouse => {
            body.hovered = root.tool.lineAt(body.at(mouse), root.reach / root.scaling)
            if (body.hovered !== MaskTool.Grip.None)
                root.tool.grabLine(body.hovered, body.at(mouse))
            else
                // To what is below, which takes the focus.
                mouse.accepted = false
        }
        onPositionChanged: mouse => {
            if (body.pressed)
                root.tool.drag(body.at(mouse))
            else
                body.hovered = root.tool.lineAt(body.at(mouse), root.reach / root.scaling)
        }
        onReleased: root.tool.release()
        onCanceled: root.tool.release()
    }

    // Lines have no end of their own.
    Item {
        x: root.editor.crop.x * root.scaling
        y: root.editor.crop.y * root.scaling
        width: root.editor.crop.width * root.scaling
        height: root.editor.crop.height * root.scaling
        visible: !root.round
        clip: true

        Item {
            x: -parent.x
            y: -parent.y

            Line { points: root.line(0, 2) }
            Line { points: root.line(2, 4); dashed: true }
            Line { points: root.line(4, 6); dashed: true }
        }
    }
    Item {
        id: circle

        readonly property int corners: root.tool.lines.length / 2

        function closed(points: list<point>): list<point> {
            return points.length > 0 ? [...points, points[0]] : []
        }

        visible: root.round

        Line { points: circle.closed(root.line(circle.corners, 2 * circle.corners)); dashed: true }
        Line {
            points: {
                const top = root.tool.grips[4]
                return top === undefined ? [] : [Qt.point(top.x * root.scaling, top.y * root.scaling), root.place(4)]
            }
        }
        Line { points: circle.closed(root.line(0, circle.corners)) }
    }

    Repeater {
        // Not the handles, which would be made anew whenever one of them moves.
        model: root.tool.grips.length

        MouseArea {
            id: handle

            required property int index
            readonly property var held: root.handles[handle.index]
            readonly property int grip: handle.held?.grip ?? MaskTool.Grip.None
            readonly property bool turns: handle.grip === MaskTool.Grip.Turn
            readonly property point place: root.place(handle.index)

            function text(): string {
                if (handle.turns)
                    return qsTr("%1°").arg(Math.round(root.tool.angle))
                const [point, frame] = [root.tool.grips[handle.index], root.editor.frame]
                return point === undefined ? ""
                    : qsTr("%1 % from the left, %2 % from the top").arg(Math.round(100 * point.x / frame.width))
                                                                   .arg(Math.round(100 * point.y / frame.height))
            }

            function move(x: int, y: int, far: bool) {
                root.tool.reshaping = true
                if (handle.turns) {
                    root.tool.turn((x + y) * (far ? root.longTurnStep : root.turnStep))
                } else {
                    const step = (far ? root.longStep : root.step) * Math.max(root.editor.frame.width, root.editor.frame.height)
                    const from = root.tool.grips[handle.index]
                    root.tool.put(handle.grip, Qt.point(from.x + x * step, from.y + y * step))
                }
                root.editor.settle()
                handle.Accessible.announce(handle.text())
            }

            objectName: "maskHandle" + handle.index
            x: handle.place.x - width / 2
            y: handle.place.y - height / 2
            width: 40
            height: 40
            activeFocusOnTab: true
            preventStealing: true
            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
            Accessible.role: Accessible.Grip
            Accessible.name: handle.held?.label ?? ""
            Accessible.description: handle.text()

            onPressed: mouse => {
                handle.forceActiveFocus(Qt.MouseFocusReason)
                root.tool.grab(handle.grip, root.inFrame(handle.place), root.inFrame(handle.mapToItem(root, mouse.x, mouse.y)))
            }
            onPositionChanged: mouse => root.tool.drag(root.inFrame(handle.mapToItem(root, mouse.x, mouse.y)))
            onReleased: root.tool.release()
            onCanceled: root.tool.release()

            Keys.onLeftPressed: event => handle.move(-1, 0, event.modifiers & Qt.ShiftModifier)
            Keys.onRightPressed: event => handle.move(1, 0, event.modifiers & Qt.ShiftModifier)
            Keys.onUpPressed: event => handle.move(0, -1, event.modifiers & Qt.ShiftModifier)
            Keys.onDownPressed: event => handle.move(0, 1, event.modifiers & Qt.ShiftModifier)
            Keys.onReleased: event => {
                if (!event.isAutoRepeat)
                    root.tool.release()
                event.accepted = false
            }
            onActiveFocusChanged: if (!activeFocus) root.tool.release()

            Rectangle {
                anchors.centerIn: parent
                width: handle.grip === MaskTool.Grip.Whole ? 18 : 12
                height: width
                radius: width / 2
                color: handle.activeFocus ? Theme.accent : Theme.text
                border.width: 1
                border.color: Theme.lineEdge
            }
        }
    }
}
