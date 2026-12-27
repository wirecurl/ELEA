import QtQuick
import QtQuick.Controls.Basic
import Elea

// Credits GeoNames for the names of places, as its licence asks; opens its site.
AbstractButton {
    id: root

    text: qsTr("Place names: GeoNames, CC BY 4.0")
    Accessible.name: text
    padding: 0
    hoverEnabled: true
    onClicked: Qt.openUrlExternally("https://www.geonames.org/")
    contentItem: AppLabel {
        text: root.text
        color: Theme.tertiaryText
        font.pixelSize: 12
        font.underline: root.hovered
    }
}
