import QtQuick
import QtQuick.Controls.Basic
import Elea

// The month of an asset with where its photos were taken and how many there are.
Item {
    id: root

    required property Assets assets
    required property int assetIndex

    Column {
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 16
        width: parent.width
        spacing: 2

        Label {
            width: parent.width
            // Reading the count ties this to a reload, after which it may be another month.
            text: root.assets.count === 0 ? "" : root.assets.monthText(root.assetIndex)
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 28
            font.weight: Font.ExtraBold
            font.letterSpacing: -0.7
        }
        Label {
            width: parent.width
            // Here too: the month may hold others.
            text: root.assets.count === 0 ? ""
                  : [root.assets.placesText(root.assetIndex, Assets.Month),
                     qsTr("%Ln item(s)", "", root.assets.sectionSize(root.assetIndex, Assets.Month))]
                    .filter(part => part !== "").join("  ·  ")
            elide: Text.ElideRight
            color: Theme.secondaryText
            font.pixelSize: 14
            font.weight: Font.Medium
        }
    }
}
