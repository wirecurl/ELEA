pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Controls.impl
import Elea

// The whole video from left to right, with a handle at each end of the part that is kept and the place it is at, which
// goes where one presses.
Item {
    id: root

    required property TrimDraft draft
    // Of the whole video, for its pictures alone.
    required property url video
    // In milliseconds of the whole.
    required property real place
    // What an arrow key moves by, and the same with Shift.
    readonly property int step: 100
    readonly property int largeStep: 1000
    // How wide a handle is, which stands outside of what it keeps.
    readonly property real grip: 20

    // The picture at a place is to be seen.
    signal sought(real at)

    function toPlace(at: real): real {
        return draft.whole > 0 ? grip + at / draft.whole * film.width : grip
    }

    implicitHeight: 60

    Rectangle {
        id: film
        x: root.grip
        width: root.width - 2 * root.grip
        height: root.height
        radius: 4
        color: Theme.control
        clip: true

        Row {
            Repeater {
                id: pictures
                model: FilmStrip {
                    objectName: "pictures"
                    source: root.video
                    shape: film.height > 0 ? film.width / film.height : 0
                }

                StylePicture {
                    required property var picture
                    width: film.width / pictures.count
                    height: film.height
                    image: picture
                }
            }
        }
    }

    component Shade: Rectangle {
        height: root.height
        color: Qt.alpha(Theme.viewerBackground, 0.72)
    }
    Shade { x: root.grip; width: root.toPlace(root.draft.start) - x }
    Shade { x: root.toPlace(root.draft.end); width: root.width - root.grip - x }

    Slider {
        id: playhead
        objectName: "place"
        x: root.grip - handle.width / 2
        width: film.width + handle.width
        height: root.height
        padding: 0
        from: 0
        to: Math.max(1, root.draft.whole)
        value: root.place
        stepSize: root.step
        Accessible.name: qsTr("Place in the video")
        Accessible.description: root.draft.placeText(root.place)
        onMoved: root.sought(value)
        Keys.onPressed: event => {
            const by = event.key === Qt.Key_Right ? root.largeStep : event.key === Qt.Key_Left ? -root.largeStep : 0
            event.accepted = by !== 0 && Boolean(event.modifiers & Qt.ShiftModifier)
            if (event.accepted)
                root.sought(Math.max(0, Math.min(root.draft.whole, root.place + by)))
        }

        background: Item {}
        handle: Rectangle {
            x: playhead.visualPosition * (playhead.availableWidth - width)
            y: -4
            width: 4
            height: root.height + 8
            radius: 2
            color: Theme.text
            border.width: 1
            border.color: playhead.visualFocus ? Theme.accent : Theme.lineEdge
            scale: playhead.visualFocus || playhead.pressed ? 1.1 : 1
        }
    }

    // Around what is kept.
    Repeater {
        model: 2
        Rectangle {
            required property int index
            x: root.toPlace(root.draft.start)
            y: index * (root.height - height)
            width: root.toPlace(root.draft.end) - x
            height: 3
            color: Theme.accent
        }
    }

    RangeSlider {
        id: range
        objectName: "range"

        // How far the pointer is from the end it took, so that this does not leap to it.
        property real held: 0
        property bool begun: false

        function take(node: var, before: real, set: var) {
            if (!begun)
                held = before - node.value
            begun = true
            const isAtTheEdge = node.value <= from || node.value >= to
            set(node.value + (isAtTheEdge ? 0 : held))
            follow()
        }

        // Both at once, since neither goes beyond the other.
        function follow() {
            range.setValues(root.draft.start, root.draft.end)
        }

        x: root.grip - first.handle.width / 2
        width: film.width + first.handle.width
        height: root.height
        padding: 0
        from: 0
        to: Math.max(1, root.draft.whole)
        stepSize: root.step
        // Between the handles one presses the pictures.
        containmentMask: QtObject {
            function contains(point: point): bool {
                const start = root.toPlace(root.draft.start) - range.x
                const end = root.toPlace(root.draft.end) - range.x
                return (point.x <= start && point.x >= start - root.grip) || (point.x >= end && point.x <= end + root.grip)
            }
        }
        background: Item {}

        first.onMoved: take(first, root.draft.start, at => root.draft.setStart(at))
        second.onMoved: take(second, root.draft.end, at => root.draft.setEnd(at))
        first.onPressedChanged: begun = false
        second.onPressedChanged: begun = false
        Component.onCompleted: follow()

        first.handle: Handle {
            objectName: "start"
            visualPosition: range.first.visualPosition
            at: root.draft.start
            Accessible.name: qsTr("Start")
            isStart: true
            onNudged: by => root.draft.setStart(root.draft.start + by)
        }
        second.handle: Handle {
            objectName: "end"
            visualPosition: range.second.visualPosition
            at: root.draft.end
            Accessible.name: qsTr("End")
            isStart: false
            onNudged: by => root.draft.setEnd(root.draft.end + by)
        }

        Connections {
            target: root.draft
            function onChanged() { range.follow() }
        }
    }

    // As wide as a line, where its end of the part is; what one takes is beside it.
    component Handle: Item {
        id: handle

        required property real visualPosition
        required property real at
        required property bool isStart

        signal nudged(real by)

        x: visualPosition * (range.availableWidth - width)
        width: 2
        height: root.height

        Accessible.role: Accessible.Slider
        Accessible.description: root.draft.placeText(at)
        Accessible.onIncreaseAction: nudged(root.step)
        Accessible.onDecreaseAction: nudged(-root.step)
        Keys.onPressed: event => {
            const towards = event.key === Qt.Key_Right ? 1 : event.key === Qt.Key_Left ? -1 : 0
            event.accepted = towards !== 0
            if (event.accepted)
                handle.nudged(towards * (event.modifiers & Qt.ShiftModifier ? root.largeStep : root.step))
        }

        Rectangle {
            x: handle.isStart ? handle.width / 2 - width : handle.width / 2
            width: root.grip
            height: parent.height
            topLeftRadius: handle.isStart ? 8 : 0
            bottomLeftRadius: topLeftRadius
            topRightRadius: handle.isStart ? 0 : 8
            bottomRightRadius: topRightRadius
            color: Theme.accent
            border.width: handle.activeFocus ? 2 : 0
            border.color: Theme.text

            HoverHandler { cursorShape: Qt.SizeHorCursor }
            IconImage {
                anchors.centerIn: parent
                source: Theme.icon(handle.isStart ? "previous" : "next")
                sourceSize: Qt.size(16, 16)
            }
        }
    }
}
