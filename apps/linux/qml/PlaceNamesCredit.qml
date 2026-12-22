import QtQuick
import QtQuick.Controls.Basic
import Elea

// Credits GeoNames for the names of places, as its licence asks; opens its site.
AbstractButton {
    id: root

    property color color: Theme.tertiaryText
    property int pixelSize: 12

    padding: 0
    hoverEnabled: true
    onClicked: Qt.openUrlExternally("https://www.geonames.org/")
    contentItem: Label {
        text: qsTr("Place names: GeoNames, CC BY 4.0")
        color: root.color
        font.pixelSize: root.pixelSize
        font.underline: root.hovered
    }
}
