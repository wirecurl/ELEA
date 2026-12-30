pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Lies over a photo, whose frame begins at `corner`. A click on a red pupil corrects it; the ring around one that is red no
// more is chosen by a click and dragged to another pupil. Rings take the focus.
MouseArea {
    id: root

    required property EyeTool tool
    required property point corner
    // What the pointer is over or holds.
    property int under: EyeTool.Under.Outside
    property bool reducedMotion: Application.styleHints.accessibility.motionPreference === Qt.ReducedMotion
    // Whether it was ever seen.
    property bool opened: false

    // The user is rid of the last correction by a key.
    signal removedLast()

    function at(mouse: MouseEvent): point {
        return Qt.point(mouse.x - root.corner.x, mouse.y - root.corner.y)
    }

    Component.onCompleted: root.opened = root.visible
    onVisibleChanged: if (root.visible) root.opened = true
    hoverEnabled: true
    preventStealing: true
    cursorShape: root.under === EyeTool.Under.Photo ? Qt.CrossCursor
                 : root.under === EyeTool.Under.Mark ? Qt.SizeAllCursor : Qt.ArrowCursor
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
    onReleased: root.tool.release(true)
    onCanceled: root.tool.release(false)

    Repeater {
        model: root.tool.searched

        MarkRing {
            id: waiting

            required property var modelData

            objectName: "searchedEye"
            x: root.corner.x + waiting.modelData.place.x
            y: root.corner.y + waiting.modelData.place.y
            reach: waiting.modelData.reach

            SequentialAnimation {
                loops: Animation.Infinite
                running: !root.reducedMotion

                NumberAnimation { target: waiting; property: "opacity"; to: 0.5; duration: 700; easing.type: Easing.InOutQuad }
                NumberAnimation { target: waiting; property: "opacity"; to: 1; duration: 700; easing.type: Easing.InOutQuad }
            }
        }
    }

    Repeater {
        // As many as there can be: they would all be made anew with another number, and the focus would be lost.
        model: root.opened ? root.tool.most : 0

        MarkRing {
            id: mark

            required property int index
            readonly property var eye: root.tool.marks[mark.index]
            readonly property bool chosen: mark.index === root.tool.chosen

            objectName: "eyeMark" + mark.index
            x: root.corner.x + (mark.eye?.place.x ?? 0)
            y: root.corner.y + (mark.eye?.place.y ?? 0)
            reach: mark.eye?.reach ?? 0
            color: mark.activeFocus ? Theme.accent : Theme.text
            visible: mark.eye !== undefined && mark.eye.seen
            opacity: mark.activeFocus ? 1 : !root.tool.showsMarks ? 0 : mark.chosen ? 1 : 0.6
            activeFocusOnTab: true
            Accessible.role: Accessible.Grip
            Accessible.focusable: true
            Accessible.name: qsTr("Red eye %1").arg(mark.index + 1)
            Accessible.description: qsTr("Delete undoes its correction")

            onActiveFocusChanged: if (mark.activeFocus && !mark.chosen) root.tool.choose(mark.index)
            Keys.onDeletePressed: {
                const last = mark.index === root.tool.marks.length - 1
                root.tool.remove(!last)
                if (last)
                    root.removedLast()
            }
        }
    }
}
