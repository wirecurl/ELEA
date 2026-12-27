pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Shapes
import Elea

// Lies over a photo, whose frame begins at `corner`. A click sets a spot and a drag a stroke; the chosen spot and what it
// shows have outlines, by which they are dragged, and a click on the mark of another one chooses that. Marks take the
// focus and the arrow keys.
MouseArea {
    id: root

    required property SpotTool tool
    required property point corner
    // What the pointer is over or holds.
    property int under: SpotTool.Under.Outside
    readonly property bool free: root.under === SpotTool.Under.Photo
    readonly property var chosenMark: root.tool.marks[root.tool.chosen]
    // Whether what the chosen spot shows can be taken.
    readonly property bool sourced: root.chosenMark !== undefined && root.chosenMark.seen && root.tool.sourceOutline.length > 0
    // How large the chosen spot is on the screen.
    readonly property real reach: root.chosenMark !== undefined ? root.tool.radiusAt(root.chosenMark.place) : 0
    // Smaller where it would hide what the spot shows.
    readonly property real handle: Math.min(Math.max(root.reach, 8), 18)
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion
    readonly property real dot: 10
    // Whether it was ever seen.
    property bool opened: false

    // The user is rid of the last spot by a key.
    signal removedLast()

    function at(mouse: MouseEvent): point {
        return Qt.point(mouse.x - root.corner.x, mouse.y - root.corner.y)
    }

    Component.onCompleted: root.opened = root.visible
    onVisibleChanged: if (root.visible) root.opened = true
    hoverEnabled: true
    preventStealing: true
    // The ring says it.
    cursorShape: root.free ? Qt.BlankCursor
                 : root.under === SpotTool.Under.Mark ? Qt.PointingHandCursor
                 : root.under === SpotTool.Under.Outside ? Qt.ArrowCursor : Qt.SizeAllCursor
    onPressed: mouse => {
        root.forceActiveFocus(Qt.MouseFocusReason)
        root.under = root.tool.under(root.at(mouse))
        // To what is below, which does nothing with it.
        mouse.accepted = root.tool.press(root.at(mouse))
    }
    onPositionChanged: mouse => {
        if (root.pressed)
            root.tool.goTo(root.at(mouse))
        else
            root.under = root.tool.under(root.at(mouse))
    }
    onReleased: mouse => {
        root.tool.release(true)
        // Without a ring on what was just set, until the pointer moves.
        root.under = SpotTool.Under.Outside
    }
    onCanceled: root.tool.release(false)

    // What a stroke covers.
    component Trail: Shape {
        id: trail

        required property var stroke

        // Else it would be brighter where it crosses itself.
        layer.enabled: true
        layer.samples: 4
        opacity: 0.4

        ShapePath {
            strokeWidth: trail.stroke.width
            strokeColor: Theme.text
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            joinStyle: ShapePath.RoundJoin
            PathPolyline { path: trail.stroke.points }
        }
    }

    component Pulse: SequentialAnimation {
        id: pulse
        required property Item over

        loops: Animation.Infinite

        NumberAnimation { target: pulse.over; property: "opacity"; to: 0.5; duration: 700; easing.type: Easing.InOutQuad }
        NumberAnimation { target: pulse.over; property: "opacity"; to: 1; duration: 700; easing.type: Easing.InOutQuad }
    }

    Repeater {
        model: root.tool.searched

        Item {
            id: waiting

            required property var modelData

            objectName: "searchedSpot"
            anchors.fill: parent

            Trail {
                anchors.fill: parent
                stroke: waiting.modelData
                transform: Translate { x: root.corner.x; y: root.corner.y }
            }
            MarkLine {
                x: root.corner.x
                y: root.corner.y
                lines: waiting.modelData.outline
            }
            Pulse {
                over: waiting
                running: !root.reducedMotion
            }
        }
    }
    Repeater {
        model: root.tool.drawn

        Trail {
            required property var modelData

            anchors.fill: parent
            stroke: modelData
            transform: Translate { x: root.corner.x; y: root.corner.y }
        }
    }

    Item {
        x: root.corner.x
        y: root.corner.y
        visible: root.tool.showsMarks

        MarkLine {
            id: outline
            objectName: "spotOutline"
            lines: root.tool.outline

            Pulse {
                over: outline
                running: root.tool.changing && !root.reducedMotion
                onStopped: outline.opacity = 1
            }
        }
        Item {
            visible: root.sourced && !root.tool.sizing

            MarkLine {
                objectName: "spotSource"
                lines: root.tool.sourceOutline
                dashed: true
            }
            // From what it shows to the spot.
            MarkLine {
                readonly property real tip: 5

                lines: {
                    if (!root.sourced)
                        return []
                    const [from, to] = [root.chosenMark.source, root.chosenMark.place]
                    const length = Math.hypot(to.x - from.x, to.y - from.y)
                    const [right, down] = [(to.x - from.x) / length, (to.y - from.y) / length]
                    const [begin, end] = [root.handle / 2 + 3, length - root.reach]
                    if (!(end - begin >= 8))
                        return []
                    const along = (far, beside) => Qt.point(from.x + far * right - beside * down, from.y + far * down + beside * right)
                    return [[along(begin, 0), along(end, 0)], [along(end - tip, -tip), along(end, 0), along(end - tip, tip)]]
                }
            }
        }
    }

    Repeater {
        id: marks
        // As many as there can be: they would all be made anew with another number, and the focus would be lost.
        model: root.opened ? root.tool.most : 0

        Item {
            id: mark

            required property int index
            readonly property var spot: root.tool.marks[mark.index]
            readonly property bool chosen: mark.index === root.tool.chosen
            // The chosen one is where what it shows is held.
            readonly property bool held: mark.chosen && root.sourced
            readonly property point place: mark.spot === undefined ? Qt.point(0, 0) : mark.held ? mark.spot.source : mark.spot.place

            function text(): string {
                return mark.spot === undefined ? "" : qsTr("Source at %1").arg(
                    qsTr("%1 % from the left, %2 % from the top").arg(mark.spot.left).arg(mark.spot.top))
            }

            function move(right: int, down: int, modifiers: int) {
                root.tool.nudge(right, down, Boolean(modifiers & Qt.ShiftModifier))
                mark.Accessible.announce(mark.text())
            }

            objectName: "spotMark" + mark.index
            x: root.corner.x + mark.place.x - width / 2
            y: root.corner.y + mark.place.y - height / 2
            width: 40
            height: 40
            visible: mark.spot !== undefined && mark.spot.seen && !root.tool.sizing
            opacity: root.tool.showsMarks || mark.activeFocus ? 1 : 0
            activeFocusOnTab: true
            Accessible.role: Accessible.Grip
            Accessible.focusable: true
            Accessible.name: qsTr("Spot %1").arg(mark.index + 1)
            Accessible.description: mark.text()

            onActiveFocusChanged: if (mark.activeFocus && !mark.chosen) root.tool.choose(mark.index)
            Keys.onLeftPressed: event => mark.move(-1, 0, event.modifiers)
            Keys.onRightPressed: event => mark.move(1, 0, event.modifiers)
            Keys.onUpPressed: event => mark.move(0, -1, event.modifiers)
            Keys.onDownPressed: event => mark.move(0, 1, event.modifiers)
            Keys.onDeletePressed: {
                const last = mark.index === root.tool.marks.length - 1
                root.tool.remove(!last)
                if (last)
                    root.removedLast()
            }

            Rectangle {
                anchors.centerIn: parent
                width: mark.held ? root.handle : root.dot
                height: width
                radius: width / 2
                color: mark.activeFocus ? Theme.accent : Theme.text
                border.width: 1
                border.color: Theme.lineEdge
            }
        }
    }

    component Ring: Rectangle {
        required property real reach

        x: -reach
        y: -reach
        width: 2 * reach
        height: 2 * reach
        radius: reach
        color: "transparent"
        border.color: Theme.text
    }

    // How large the next spot is: under the pointer, or in the middle while its size is being changed.
    Item {
        id: ring

        readonly property point middle: root.tool.sizing ? Qt.point(root.width / 2, root.height / 2) : Qt.point(root.mouseX, root.mouseY)
        readonly property real reach: {
            // It goes by the size as well.
            const [, at] = [root.tool.size, ring.middle]
            return root.tool.radiusAt(Qt.point(at.x - root.corner.x, at.y - root.corner.y))
        }

        objectName: "spotRing"
        x: ring.middle.x
        y: ring.middle.y
        visible: root.tool.sizing ? root.tool.chosen < 0 : root.free && (root.containsMouse || root.pressed)

        Ring {
            reach: ring.reach + 0.75
            border.width: 3
            border.color: Theme.lineEdge
        }
        Ring {
            reach: ring.reach
            border.width: 1.5
        }
    }
}
