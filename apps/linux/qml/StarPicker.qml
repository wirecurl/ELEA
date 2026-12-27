pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Chooses one to five stars. Pressing the chosen one again takes them away.
Row {
    id: root

    // 0 for none.
    required property int stars

    signal chosen(int stars)

    // The icons, not their grounds, in line with what is above and below.
    leftPadding: -10

    Repeater {
        model: 5

        IconButton {
            id: star
            required property int index
            readonly property int number: star.index + 1
            readonly property bool lit: star.number <= root.stars

            objectName: "star" + star.number
            iconName: star.lit ? "star-filled" : "star"
            color: star.lit ? Theme.text : Theme.secondaryText
            tip: qsTr("%Ln star(s)", "", star.number)
            Accessible.role: Accessible.RadioButton
            Accessible.checkable: true
            Accessible.checked: star.number === root.stars
            onClicked: root.chosen(star.number === root.stars ? 0 : star.number)
        }
    }
}
