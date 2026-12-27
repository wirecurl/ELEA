import QtQuick
import Elea

// Whether photos have all of several keywords or at least one.
Column {
    id: root

    required property bool all

    signal chosen(bool all)

    spacing: 8

    AppLabel {
        text: qsTr("How many of these keywords a photo has")
        color: Theme.secondaryText
        font.pixelSize: 13
        font.weight: Font.DemiBold
    }
    SegmentedControl {
        objectName: "keywordsMatch"
        options: [
            { value: 0, label: qsTr("All of them") },
            { value: 1, label: qsTr("Any of them") }
        ]
        current: root.all ? 0 : 1
        onChosen: value => root.chosen(value === 0)
    }
}
