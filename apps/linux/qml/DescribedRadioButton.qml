import QtQuick
import Elea

// One of a few options of which one is chosen, with what it means below its name.
AppRadioButton {
    id: root

    required property string description

    Accessible.description: root.description

    contentItem: Column {
        leftPadding: root.indicator.width + root.spacing
        spacing: 2

        AppLabel {
            width: root.availableWidth - parent.leftPadding
            text: root.text
            wrapMode: Text.Wrap
            color: root.enabled ? Theme.text : Theme.tertiaryText
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        AppLabel {
            width: root.availableWidth - parent.leftPadding
            text: root.description
            wrapMode: Text.Wrap
            color: root.enabled ? Theme.secondaryText : Theme.tertiaryText
            font.pixelSize: 13
        }
    }
}
