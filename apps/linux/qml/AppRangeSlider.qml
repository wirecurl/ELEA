pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// A slider with two handles in the look of the app, for a range of brightness.
RangeSlider {
    id: root

    // What each handle is called.
    property string firstName
    property string secondName

    // By a double click or Delete.
    signal reset()

    // Has whoever drags one of them do so no longer.
    function letGo() {
        if (!root.first.pressed && !root.second.pressed)
            return
        root.enabled = false
        root.enabled = true
    }

    implicitHeight: 28

    // After the slider let go, which would set it to where the pointer is.
    TapHandler { onDoubleTapped: Qt.callLater(root.reset) }

    component Handle: Rectangle {
        id: handle

        required property real position
        required property bool held
        required property string name
        required property real value

        signal moved(real by)

        x: root.leftPadding + position * (root.availableWidth - width)
        y: root.topPadding + (root.availableHeight - height) / 2
        width: 14
        height: 14
        radius: 7
        color: Theme.text
        border.width: activeFocus ? 2 : 1
        border.color: activeFocus ? Theme.accent : Theme.lineEdge
        scale: held || activeFocus ? 1 : 0.8
        Behavior on scale { NumberAnimation { duration: 120 } }

        Accessible.role: Accessible.Slider
        Accessible.name: name
        Accessible.description: String(Math.round(value))
        Keys.onPressed: event => {
            const forward = event.key === Qt.Key_Right || event.key === Qt.Key_Up
            const back = event.key === Qt.Key_Left || event.key === Qt.Key_Down
            if (event.key === Qt.Key_Delete || event.key === Qt.Key_Backspace) {
                root.reset()
            } else if ((forward || back) && event.modifiers & Qt.ShiftModifier) {
                handle.moved((forward ? 10 : -10) * root.stepSize)
            } else {
                event.accepted = false
                return
            }
            event.accepted = true
        }
    }

    background: Rectangle {
        x: root.leftPadding
        y: root.topPadding + (root.availableHeight - height) / 2
        width: root.availableWidth
        height: 6
        radius: height / 2
        border.width: 1
        border.color: Theme.outline
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0; color: "black" }
            GradientStop { position: 1; color: "white" }
        }

        // What the range leaves out.
        Rectangle {
            width: root.first.visualPosition * parent.width
            height: parent.height
            radius: parent.radius
            color: Qt.alpha(Theme.surface, 0.75)
        }
        Rectangle {
            x: root.second.visualPosition * parent.width
            width: parent.width - x
            height: parent.height
            radius: parent.radius
            color: Qt.alpha(Theme.surface, 0.75)
        }
    }

    first.handle: Handle {
        objectName: "first"
        position: root.first.visualPosition
        held: root.first.pressed || root.first.hovered
        value: root.first.value
        name: root.firstName
        onMoved: by => {
            root.first.value += by
            root.first.moved()
        }
    }
    second.handle: Handle {
        objectName: "second"
        position: root.second.visualPosition
        held: root.second.pressed || root.second.hovered
        value: root.second.value
        name: root.secondName
        onMoved: by => {
            root.second.value += by
            root.second.moved()
        }
    }
}
