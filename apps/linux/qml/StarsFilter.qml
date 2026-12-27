import QtQuick
import Elea

// Chooses at least so many stars, or photos without any.
Row {
    id: root

    // 0 for any.
    required property int stars
    required property bool unrated
    property bool offersUnrated: true

    signal chosen(int stars, bool unrated)

    spacing: 10

    StarPicker {
        stars: root.stars
        onChosen: stars => root.chosen(stars, false)
    }
    Choice {
        objectName: "unrated"
        anchors.verticalCenter: parent.verticalCenter
        visible: root.offersUnrated || root.unrated
        text: qsTr("Without stars")
        chosen: root.unrated
        onClicked: root.chosen(0, !root.unrated)
    }
}
