import QtQuick
import QtQuick.Controls.Basic
import Elea

// One of a few options of which one is chosen, in the look of the app.
RadioButton {
    id: root

    leftPadding: 0
    spacing: 10
    font.pixelSize: 14
    Accessible.name: text

    indicator: RadioMark {
        x: root.leftPadding
        y: root.topPadding + (root.availableHeight - height) / 2
        button: root
    }
    contentItem: AppLabel {
        leftPadding: root.indicator.width + root.spacing
        verticalAlignment: Text.AlignVCenter
        text: root.text
        font: root.font
        color: root.enabled ? Theme.text : Theme.tertiaryText
        elide: Text.ElideRight
    }
}
