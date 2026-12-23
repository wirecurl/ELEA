import QtQuick
import QtQuick.Controls.Basic
import Elea

// Asks before something that cannot be taken back.
AppDialog {
    id: root

    property string text

    Label {
        width: 380
        wrapMode: Text.Wrap
        text: root.text
        color: Theme.secondaryText
        font.pixelSize: 14
    }
}
