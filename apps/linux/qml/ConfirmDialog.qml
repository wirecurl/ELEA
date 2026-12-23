import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks before something that cannot be taken back.
AppDialog {
    id: root

    property string text

    // On its own the dialog would take the width of the text on one line.
    contentWidth: 380

    contentItem: Label {
        wrapMode: Text.Wrap
        text: root.text
        color: Theme.secondaryText
        font.pixelSize: 14
    }
}
