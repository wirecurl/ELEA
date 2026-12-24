import QtQuick
import QtQuick.Controls.Basic
import Elea

// A slider in the look of the app.
Slider {
    id: root

    // The value the track is lit from up to the handle, with a mark there when it is not at an end.
    property real neutral: from
    // What the track stands for from its left end to its right, in colours at equal distances; none for a plain one.
    property list<color> track

    function trackColor(at: real): color {
        if (root.track.length === 0)
            return "transparent"
        const place = at * (root.track.length - 1)
        const from = root.track[Math.floor(place)]
        const to = root.track[Math.ceil(place)]
        const part = place - Math.floor(place)
        return Qt.rgba(from.r + (to.r - from.r) * part, from.g + (to.g - from.g) * part, from.b + (to.b - from.b) * part, 1)
    }

    background: Rectangle {
        id: groove

        // Where the middle of the handle is at a place between 0 and 1.
        function reach(place: real): real {
            return root.handle.width / 2 + place * (width - root.handle.width)
        }

        readonly property real start: root.to > root.from ? (root.neutral - root.from) / (root.to - root.from) : 0
        readonly property real begin: start > 0 ? reach(start) : 0
        readonly property real reached: reach(root.visualPosition)

        x: root.leftPadding
        y: root.topPadding + (root.availableHeight - height) / 2
        width: root.availableWidth
        height: root.track.length > 0 ? 6 : 4
        radius: height / 2
        color: Qt.rgba(1, 1, 1, 0.22)

        Rectangle {
            anchors.fill: parent
            visible: root.track.length > 0
            radius: parent.radius
            // Six parts are enough for two, three and seven colours.
            gradient: Gradient {
                orientation: Gradient.Horizontal
                GradientStop { position: 0; color: root.trackColor(0) }
                GradientStop { position: 1 / 6; color: root.trackColor(1 / 6) }
                GradientStop { position: 2 / 6; color: root.trackColor(2 / 6) }
                GradientStop { position: 3 / 6; color: root.trackColor(3 / 6) }
                GradientStop { position: 4 / 6; color: root.trackColor(4 / 6) }
                GradientStop { position: 5 / 6; color: root.trackColor(5 / 6) }
                GradientStop { position: 1; color: root.trackColor(1) }
            }
        }
        Rectangle {
            visible: root.track.length === 0
            x: Math.min(groove.begin, groove.reached)
            width: Math.abs(groove.reached - groove.begin)
            height: parent.height
            radius: groove.radius
            color: Theme.text
        }
        Rectangle {
            visible: groove.start > 0 && groove.start < 1
            x: groove.begin - width / 2
            y: (parent.height - height) / 2
            width: 2
            height: 12
            radius: 1
            color: Qt.rgba(1, 1, 1, 0.4)
        }
    }

    handle: Rectangle {
        x: root.leftPadding + root.visualPosition * (root.availableWidth - width)
        y: root.topPadding + (root.availableHeight - height) / 2
        width: 14
        height: 14
        radius: 7
        color: Theme.text
        border.width: root.visualFocus ? 2 : 0
        border.color: Theme.accent
        scale: root.pressed || root.hovered || root.visualFocus ? 1 : 0.7
        Behavior on scale { NumberAnimation { duration: 120 } }
    }
}
